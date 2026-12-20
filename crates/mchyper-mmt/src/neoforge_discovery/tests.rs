use super::maven::*;
use super::*;
use std::cmp::Ordering;

#[test]
fn maven_ordering_follows_qualifiers_and_padding() {
    let v = ArtifactVersion::parse;
    assert_eq!(v("1.0").cmp(&v("1")), Ordering::Equal);
    assert_eq!(v("1.0-alpha").cmp(&v("1.0")), Ordering::Less);
    assert_eq!(v("1.0-SNAPSHOT").cmp(&v("1.0-rc1")), Ordering::Greater);
    assert_eq!(v("1.0-ga").cmp(&v("1.0")), Ordering::Equal);
    assert_eq!(v("1.0-sp").cmp(&v("1.0")), Ordering::Greater);
    assert_eq!(v("1.0.82+mc1.21.1").cmp(&v("1.0.81+mc1.21.1")), Ordering::Greater);
    assert_eq!(v("0.33.0").cmp(&v("0.27.1")), Ordering::Greater);
    assert_eq!(v("0.0.77.116").cmp(&v("0.0.77")), Ordering::Greater);
    assert_eq!(v("12345678901234567890").cmp(&v("123456789012345678")), Ordering::Greater);
}

#[test]
fn ranges_restrict_like_maven() {
    let r = |s: &str| VersionRange::parse(s).unwrap();
    let joined = r("[0.22.0,)").restrict(&r("[0.27.1,)"));
    assert!(joined.recommended.is_none() && joined.has_restrictions());
    assert!(joined.contains(&ArtifactVersion::parse("0.33.0")));
    assert!(!joined.contains(&ArtifactVersion::parse("0.26")));
    let bounded = r("[1.0.6,2.0)").restrict(&r("[1.0.4-30,)"));
    assert!(bounded.contains(&ArtifactVersion::parse("1.0.6")));
    assert!(!bounded.contains(&ArtifactVersion::parse("2.0")));
    assert!(VersionRange::parse("[1.0").is_err());
    assert!(VersionRange::parse("(1.0)").is_err());
    assert_eq!(r("1.2").recommended.unwrap().text, "1.2");
}

#[test]
fn module_names_follow_securejarhandler() {
    assert_eq!(file_module_name("jsoup-1.17.2.jar"), "jsoup");
    assert_eq!(file_module_name("commonmark-ext-gfm-tables-0.27.1.jar"), "commonmark.ext.gfm.tables");
    assert_eq!(file_module_name("kotlin-stdlib-2.0.0.jar"), "kotlin.stdlib");
    assert_eq!(clean_module_name("foo--bar..1x.class"), "foo.bar._1x._class");
}

#[test]
fn hash_order_matches_java_buckets() {
    // HashMap<String,_> with "b","a" inserted iterates "a","b" (97 < 98).
    let order = java_hash_order(vec![(java_string_hash("b"), "b"), (java_string_hash("a"), "a")], 16);
    assert_eq!(order, ["a", "b"]);
    // 17 and 1 share bucket 1 of 16; insertion order is kept.
    assert_eq!(java_hash_order(vec![(17, 'x'), (1, 'y'), (0, 'z')], 16), ['z', 'x', 'y']);
}

/// Compare hashes, ordering and restriction with the pinned Maven jar.
///   MCHYPER_MAVEN_CLASSPATH=maven-artifact-3.8.5.jar;commons-lang3.jar JAVA_HOME=JDK21
#[test]
#[ignore = "compares the installed JDK 21 and maven-artifact 3.8.5 jar"]
fn maven_semantics_match_java() {
    let jar = std::env::var("MCHYPER_MAVEN_CLASSPATH").expect("set MCHYPER_MAVEN_CLASSPATH");
    let java_home = PathBuf::from(std::env::var("JAVA_HOME").expect("set JAVA_HOME"));
    let versions = [
        "1", "1.0", "1.0.0", "1.0-alpha", "1.0-a1", "1.0-SNAPSHOT", "1.0-rc1", "1.0-cr1", "1.0-ga",
        "1.0-final", "1.0-sp", "1.0-foo", "1.0.82+mc1.21.1", "0.0.77.116", "21.0.8+1.21",
        "MC1.21-1.3.0+67", "1.21.1-2.0.7-neoforge", "12345678901234567890", "1234567890", "0.3.7-beta.2",
        "2.0.0+1.21.1-neoforge", "1.1.0-beta.48+1.21.1", "5486311", "0.0NONE", "", "1..2", "-1", "1-", "a.b.c",
        "000000000000000000000",
    ];
    let ranges = [
        "[1.0,)", "[1.0,2.0)", "(,1.0]", "[0.2.33]", "1.2", "[21.0,21.2)", "[1,2),[3,4)", "[0.4.10,0.5)",
        "[MC1.21-1.3.0+67,)", "[8.2.14-beta,)",
    ];
    let dir = std::env::temp_dir().join(format!("mchyper-maven-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = r#"
import org.apache.maven.artifact.versioning.*;
public class MavenOracle {
  public static void main(String[] a) throws Exception {
    var lines = java.nio.file.Files.readAllLines(java.nio.file.Path.of(a[0]));
    int split = lines.indexOf("--");
    var vs = lines.subList(0, split); var rs = lines.subList(split + 1, lines.size());
    for (String v : vs) System.out.println("H\t" + v + "\t" + new DefaultArtifactVersion(v).hashCode());
    for (String x : vs) for (String y : vs)
      System.out.println("C\t" + x + "\t" + y + "\t" + Integer.signum(new DefaultArtifactVersion(x).compareTo(new DefaultArtifactVersion(y))));
    for (String r : rs) {
      VersionRange vr = VersionRange.createFromVersionSpec(r);
      System.out.println("R\t" + r + "\t" + vr.hashCode());
      for (String r2 : rs) {
        VersionRange j = vr.restrict(VersionRange.createFromVersionSpec(r2));
        StringBuilder in = new StringBuilder();
        for (String v : vs) in.append(j.containsVersion(new DefaultArtifactVersion(v)) ? '1' : '0');
        System.out.println("X\t" + r + "\t" + r2 + "\t" + (j.getRecommendedVersion() == null ? "-" : j.getRecommendedVersion()) + "\t" + j.hasRestrictions() + "\t" + in);
      }
    }
  }
}"#;
    std::fs::write(dir.join("MavenOracle.java"), source).unwrap();
    let input = versions.iter().chain(&["--"]).chain(&ranges).cloned().collect::<Vec<_>>().join("\n");
    std::fs::write(dir.join("input.txt"), input).unwrap();
    let bin = |tool: &str| java_home.join("bin").join(format!("{tool}{}", std::env::consts::EXE_SUFFIX));
    let run = |cmd: &mut std::process::Command| {
        let out = cmd.current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    run(std::process::Command::new(bin("javac")).args(["-cp", &jar, "MavenOracle.java"]));
    let sep = if cfg!(windows) { ";" } else { ":" };
    let stock = run(std::process::Command::new(bin("java")).args(["-cp", &format!(".{sep}{jar}"), "MavenOracle", "input.txt"]));
    let mut checked = 0;
    for line in stock.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "H" => assert_eq!(ArtifactVersion::parse(f[1]).java_hash().to_string(), f[2], "hash {}", f[1]),
            "C" => {
                let got = ArtifactVersion::parse(f[1]).cmp(&ArtifactVersion::parse(f[2])) as i32;
                assert_eq!(got.to_string(), f[3], "compare {} {}", f[1], f[2]);
            }
            "R" => assert_eq!(VersionRange::parse(f[1]).unwrap().java_hash().to_string(), f[2], "range {}", f[1]),
            "X" => {
                let j = VersionRange::parse(f[1]).unwrap().restrict(&VersionRange::parse(f[2]).unwrap());
                let rec = j.recommended.as_ref().map_or("-".to_owned(), |v| v.text.clone());
                let inside: String = versions
                    .iter()
                    .map(|v| if j.contains(&ArtifactVersion::parse(v)) { '1' } else { '0' })
                    .collect();
                assert_eq!((rec.as_str(), j.has_restrictions().to_string().as_str(), inside.as_str()), (f[3], f[4], f[5]), "restrict {} {}", f[1], f[2]);
            }
            _ => continue,
        }
        checked += 1;
    }
    assert_eq!(checked, versions.len() * (versions.len() + 1) + ranges.len() * (ranges.len() + 1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn construction_order_follows_ordering_edges_only() {
    use crate::dep_graph::{DepOrdering, DepRelation, ModDepEdge, ModNode};
    let edge = |target: &str, ordering| ModDepEdge { target_id: target.into(), relation: DepRelation::Required, ordering };
    let node = |id: &str, deps| ModNode { mod_id: id.into(), deps, ..Default::default() };
    let file = |name: &str, mods: Vec<ModNode>| DiscoveredModFile {
        file_name: name.into(),
        kind: ModFileType::Mod,
        mod_ids: mods.iter().map(|m| m.mod_id.clone()).collect(),
        mods,
        module_name: name.into(),
        path: None,
        parent: None,
        nested_bytes: None,
        ambiguous_copy: false,
    };
    let report = NeoForgeDiscovery {
        files: vec![
            file("a.jar", vec![node("a", vec![edge("b", DepOrdering::After), edge("c", DepOrdering::None)])]),
            file("b.jar", vec![node("b", vec![])]),
            file("c.jar", vec![node("c", vec![edge("missing", DepOrdering::After)])]),
        ],
        ..Default::default()
    };
    let order = construction_order(&report, Path::new("does-not-exist")).unwrap();
    let ids: Vec<&str> = order.iter().map(|m| m.mod_id.as_str()).collect();
    assert_eq!(ids, ["minecraft", "b", "a", "c"]);
    assert_eq!(order[2].predecessors, ["b"]);
    assert!(order[3].predecessors.is_empty());
    let cyclic = NeoForgeDiscovery {
        files: vec![
            file("x.jar", vec![node("x", vec![edge("y", DepOrdering::After)])]),
            file("y.jar", vec![node("y", vec![edge("x", DepOrdering::After)])]),
        ],
        ..Default::default()
    };
    assert!(construction_order(&cyclic, Path::new("none")).is_err());
}
