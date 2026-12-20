//! Local-only resume. Only an entire archive is reusable. The normal complete
//! result still goes through the TSV, caller and initializer checks in Bun.
use mchyper_mmt::sha256_hex;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

type Entry = (String, String);
pub(super) struct Store {
    dir: PathBuf,
    prior: Option<PathBuf>,
    key: String,
}

fn fingerprint(root: &Path, executable: &str, mode: &str) -> String {
    let mut data = format!("archive-checkpoint-v1\n{executable}\n{mode}\n");
    for control in [
        "inputs.tsv",
        "selected.tsv",
        "libraries.tsv",
        "declarations.tsv",
        "patched-game.tsv",
        "enum.class",
        "enum.tsv",
        "enum-values.txt",
        "executable-enums.sha256",
        "support-classes.txt",
        "first-batch.txt",
    ] {
        let file = root.join(control);
        if file.try_exists().unwrap() {
            data.push_str(&format!(
                "{control}\t{}\n",
                sha256_hex(&fs::read(file).unwrap())
            ));
        }
    }
    sha256_hex(data.as_bytes())
}

impl Store {
    pub(super) fn open(root: &Path) -> Option<Self> {
        let marker = root.join("checkpoint-source.txt");
        if !marker.exists() {
            return None;
        }
        assert!(
            !root.join("nested/selected.tsv").exists(),
            "nested experiment cannot resume"
        );
        let source = fs::read_to_string(marker).unwrap();
        let bin = sha256_hex(&fs::read(env::current_exe().unwrap()).unwrap());
        let key = fingerprint(root, &bin, &env::var("MCHYPER_INTERPRET_PROBE").unwrap());
        let prior = (!source.is_empty()).then(|| {
            let dir = PathBuf::from(&source).join("checkpoints");
            assert_eq!(
                fs::read_to_string(dir.join("identity")).unwrap(),
                key,
                "cannot resume a different executable, execution mode or inputs"
            );
            dir
        });
        let dir = root.join("checkpoints");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("identity"), &key).unwrap();
        Some(Self { dir, prior, key })
    }

    pub(super) fn save(&self, jar: usize, worker: usize, entries: &[Entry]) {
        let mut body = format!("{}\t{jar}\t{worker}\n", self.key);
        for (row, errors) in entries {
            body.push_str(row);
            body.push_str(errors);
        }
        let tmp = self.dir.join(format!("{jar}.part"));
        fs::write(&tmp, format!("{}\n{body}", sha256_hex(body.as_bytes()))).unwrap();
        fs::rename(tmp, self.dir.join(format!("{jar}.tsv"))).unwrap();
    }

    pub(super) fn read(
        &self,
        jar: usize,
        indices: &[usize],
        selected: &[&str],
    ) -> Option<(usize, Vec<Entry>)> {
        let file = self.prior.as_ref()?.join(format!("{jar}.tsv"));
        if !file.try_exists().unwrap() {
            return None;
        }
        let data = fs::read_to_string(file).unwrap();
        let (digest, body) = data
            .split_once('\n')
            .expect("incomplete archive checkpoint");
        assert_eq!(
            sha256_hex(body.as_bytes()),
            digest,
            "corrupt archive checkpoint"
        );
        let (header, rows) = body.split_once('\n').unwrap();
        let mut fields = header.split('\t');
        assert_eq!(
            fields.next(),
            Some(self.key.as_str()),
            "changed checkpoint inputs"
        );
        assert_eq!(fields.next().unwrap().parse::<usize>().unwrap(), jar);
        let worker = fields.next().unwrap().parse::<usize>().unwrap();
        assert!(worker < 4 && fields.next().is_none());
        let mut lines = rows.split_inclusive('\n').peekable();
        let mut entries = Vec::with_capacity(indices.len());
        for &i in indices {
            let prefix = format!("{}\t", selected[i]);
            let row = lines.next().expect("partial archive checkpoint");
            assert!(
                row.starts_with(&prefix) && row.ends_with('\n') && row.split('\t').count() == 7,
                "changed checkpoint entrypoint"
            );
            let mut errors = String::new();
            while let Some(line) = lines.next_if(|s| s.split('\t').count() == 4) {
                assert!(
                    line.starts_with(&prefix) && line.ends_with('\n'),
                    "wrong initializer caller"
                );
                errors.push_str(line);
            }
            entries.push((row.to_owned(), errors));
        }
        assert!(lines.next().is_none(), "unexpected checkpoint rows");
        // Keep the new run independently resumable if interrupted a second time.
        self.save(jar, worker, &entries);
        Some((worker, entries))
    }
}

#[test]
fn checkpoint_keeps_siblings_and_rejects_changes() {
    let root = env::temp_dir().join(format!(
        "mc-archive-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let old = root.join("old");
    let new = root.join("new");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&new).unwrap();
    let key = fingerprint(&root, "one", "0");
    assert_ne!(key, fingerprint(&root, "two", "0"));
    assert_ne!(key, fingerprint(&root, "one", "1"));
    fs::write(root.join("support-classes.txt"), "added").unwrap();
    assert_ne!(key, fingerprint(&root, "one", "0"));
    let a = Store {
        dir: old.clone(),
        prior: None,
        key: key.clone(),
    };
    let b = Store {
        dir: new,
        prior: Some(old.clone()),
        key,
    };
    let selected = ["7\tA", "7\tB"];
    let rows = vec![
        (
            "7\tA\tm\t()V\treturned\t\tx=y,x=y\n".into(),
            "7\tA\tLib\terror\n".into(),
        ),
        ("7\tB\t\t\tfiltered\t\t\n".into(), String::new()),
    ];
    fs::write(old.join("7.part"), "torn").unwrap();
    assert!(b.read(7, &[0, 1], &selected).is_none());
    a.save(7, 2, &rows);
    assert!(std::panic::catch_unwind(|| b.read(7, &[0], &selected)).is_err());
    assert!(std::panic::catch_unwind(|| b.read(7, &[1, 0], &selected)).is_err());
    assert_eq!(b.read(7, &[0, 1], &selected), Some((2, rows)));
    fs::write(old.join("7.tsv"), "wrong\nchanged").unwrap();
    assert!(std::panic::catch_unwind(|| b.read(7, &[0, 1], &selected)).is_err());
    fs::remove_dir_all(root).unwrap();
}
