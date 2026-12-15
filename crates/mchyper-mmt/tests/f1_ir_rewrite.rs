//! End-to-end F1 proof: the structural IR rewrite fires on a
//! visited-list loop from both the `.java` and `.class`/`.jar`
//! frontends, stays off for a straight-line negative control, and
//! fires on that same straight-line shape under an enabled Server
//! Map F1 row.

use std::path::PathBuf;

use mchyper_core::ShapeHash;
use mchyper_ir::{verify_func, IrFunc, IrInst, IrOp, IrType};
use mchyper_mmt::bundle::{load_mod_from_bytes, load_mod_path, SourceKind};
use mchyper_mmt::loader::ModLoader;
use mchyper_mmt::map_jsonl::ServerMapCorpus;
use mchyper_mmt::optimize::{
    optimize_func, HOOK_INDEXED_LIST_CONTAINS, HOOK_INDEXED_LIST_INDEX_OF,
    HOOK_INDEXED_LIST_LEN, HOOK_INDEXED_LIST_NEW, HOOK_INDEXED_LIST_PUSH,
};
use mchyper_mmt::{FixFamily, ServerMapRow};

fn hook_ids(func: &IrFunc) -> Vec<u32> {
    func.blocks
        .iter()
        .flat_map(|block| block.insts.iter())
        .filter_map(|inst| match inst.op {
            IrOp::CallHost { hook_id, .. } => Some(hook_id),
            _ => None,
        })
        .collect()
}

const PIPE_DEMO_JAVA: &str = r#"
import java.util.ArrayList;
import java.util.List;

@Mod("pipe_demo")
public class PipeDemo {
  public static int countVisited(int n) {
    List<Integer> visited = new ArrayList<>();
    int i = 0;
    while (i < n) {
      if (!visited.contains(i)) { visited.add(i); }
      i = i + 1;
    }
    return visited.size();
  }
}
"#;

#[test]
fn java_mod_visited_loop_is_f1_rewritten() {
    let corpus = ServerMapCorpus::default();
    let loaded = load_mod_from_bytes("PipeDemo.java", PIPE_DEMO_JAVA.as_bytes(), &corpus)
        .expect("load .java mod");
    assert_eq!(loaded.descriptor.id, "pipe_demo");
    assert_eq!(loaded.descriptor.loader, ModLoader::SourceOnly);
    let method = loaded
        .methods
        .iter()
        .find(|m| m.method_name == "countVisited")
        .expect("countVisited lifted");
    assert_eq!(method.source_kind, SourceKind::JavaSource);
    assert!(!method.original_shape.is_zero());
    assert_eq!(method.opt.server_map_applied, Some(FixFamily::F1IndexedList));
    assert!(
        method.opt.f1_ops_rewritten >= 3,
        "f1_ops_rewritten={}",
        method.opt.f1_ops_rewritten
    );
    let hooks = hook_ids(&method.ir);
    for hook in [
        HOOK_INDEXED_LIST_NEW,
        HOOK_INDEXED_LIST_PUSH,
        HOOK_INDEXED_LIST_CONTAINS,
        HOOK_INDEXED_LIST_LEN,
    ] {
        assert!(hooks.contains(&hook), "hook {hook} rewritten: {hooks:?}");
    }
    assert_eq!(verify_func(&method.ir), Ok(()));
    eprintln!(
        "F1JAVA id={} kind={:?} f1_rewritten={} hooks={hooks:?} verify=Ok",
        loaded.descriptor.id, method.source_kind, method.opt.f1_ops_rewritten
    );
}

fn fixture_network_class() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/map/fixtures/classes/mod/mod/Network.class");
    std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Builds a valid stored-entry (method 0) jar; CRCs are ignored by
/// both jar readers in this workspace.
fn build_stored_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut jar: Vec<u8> = Vec::new();
    let mut central: Vec<(String, usize, usize)> = Vec::new();
    for (name, data) in entries {
        let offset = jar.len();
        jar.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes()); // stored
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes()); // crc (ignored)
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(data.len() as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
        jar.extend_from_slice(data);
        central.push((name.to_string(), offset, data.len()));
    }
    let cd_offset = jar.len();
    for (name, offset, size) in &central {
        jar.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&20u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes()); // stored
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*size as u32).to_le_bytes());
        jar.extend_from_slice(&(*size as u32).to_le_bytes());
        jar.extend_from_slice(&(name.len() as u16).to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u16.to_le_bytes());
        jar.extend_from_slice(&0u32.to_le_bytes());
        jar.extend_from_slice(&(*offset as u32).to_le_bytes());
        jar.extend_from_slice(name.as_bytes());
    }
    let cd_size = jar.len() - cd_offset;
    jar.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(central.len() as u16).to_le_bytes());
    jar.extend_from_slice(&(cd_size as u32).to_le_bytes());
    jar.extend_from_slice(&(cd_offset as u32).to_le_bytes());
    jar.extend_from_slice(&0u16.to_le_bytes());
    jar
}

#[test]
fn class_and_jar_mods_are_f1_rewritten() {
    let corpus = ServerMapCorpus::default();
    let class_bytes = fixture_network_class();

    // Real compiled .class.
    let loaded_class = load_mod_from_bytes("Network.class", &class_bytes, &corpus)
        .expect("load .class mod");
    let walk = loaded_class
        .methods
        .iter()
        .find(|m| m.method_name == "walk")
        .expect("walk lifted from .class");
    assert_eq!(walk.source_kind, SourceKind::ClassBytecode);
    assert!(walk.opt.f1_ops_rewritten >= 3, "f1={}", walk.opt.f1_ops_rewritten);
    let hooks = hook_ids(&walk.ir);
    for hook in [
        HOOK_INDEXED_LIST_NEW,
        HOOK_INDEXED_LIST_PUSH,
        HOOK_INDEXED_LIST_CONTAINS,
    ] {
        assert!(hooks.contains(&hook), "class hook {hook}: {hooks:?}");
    }
    assert_eq!(verify_func(&walk.ir), Ok(()));
    eprintln!(
        "F1CLASS .class walk f1_rewritten={} hooks={hooks:?} verify=Ok",
        walk.opt.f1_ops_rewritten
    );

    // Synthetic .jar: visited-list class + NeoForge descriptor.
    let toml = "modLoader=\"javafml\"\n[[mods]]\nmodId=\"visited_mod\"\nversion=\"1.0.0\"\n";
    let jar = build_stored_jar(&[
        ("META-INF/neoforge.mods.toml", toml.as_bytes()),
        ("mod/Network.class", &class_bytes),
    ]);
    let loaded_jar =
        load_mod_from_bytes("visited_mod.jar", &jar, &corpus).expect("load .jar mod");
    assert_eq!(loaded_jar.descriptor.loader, ModLoader::NeoForge);
    assert_eq!(loaded_jar.descriptor.id, "visited_mod");
    let walk = loaded_jar
        .methods
        .iter()
        .find(|m| m.method_name == "walk")
        .expect("walk lifted from .jar");
    assert_eq!(walk.source_kind, SourceKind::JarBytecode);
    assert_eq!(walk.opt.server_map_applied, Some(FixFamily::F1IndexedList));
    assert!(walk.opt.f1_ops_rewritten >= 3, "f1={}", walk.opt.f1_ops_rewritten);
    let hooks = hook_ids(&walk.ir);
    for hook in [
        HOOK_INDEXED_LIST_NEW,
        HOOK_INDEXED_LIST_PUSH,
        HOOK_INDEXED_LIST_CONTAINS,
    ] {
        assert!(hooks.contains(&hook), "jar hook {hook}: {hooks:?}");
    }
    assert_eq!(verify_func(&walk.ir), Ok(()));
    eprintln!(
        "F1JAR loader={:?} id={} kind={:?} f1_rewritten={} hooks={hooks:?} verify=Ok",
        loaded_jar.descriptor.loader,
        loaded_jar.descriptor.id,
        walk.source_kind,
        walk.opt.f1_ops_rewritten
    );
}

fn straight_line_list_func(shape: ShapeHash) -> IrFunc {
    let mut func = IrFunc::new("straight", IrType::Bool, shape);
    let entry = func.add_block();
    let elem = func.alloc_value();
    let list = func.alloc_value();
    let pushed = func.alloc_value();
    let found = func.alloc_value();
    assert!(func.push_inst(entry, IrInst::new(Some(elem), IrType::I32, IrOp::ConstI32(1))));
    assert!(func.push_inst(entry, IrInst::new(Some(list), IrType::Ref, IrOp::ListNew)));
    assert!(func.push_inst(
        entry,
        IrInst::new(Some(pushed), IrType::Bool, IrOp::ListPush { list, elem })
    ));
    assert!(func.push_inst(
        entry,
        IrInst::new(Some(found), IrType::Bool, IrOp::ListContains { list, elem })
    ));
    assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(found))));
    func
}

#[test]
fn straight_line_without_loop_or_row_is_not_rewritten() {
    let corpus = ServerMapCorpus::default();
    let func = straight_line_list_func(ShapeHash::new([7; 8]));
    let (out, stats) = optimize_func(&func, &corpus);
    assert_eq!(stats.f1_ops_rewritten, 0);
    assert_eq!(stats.server_map_applied, None);
    let ops: Vec<IrOp> = out.blocks[0].insts.iter().map(|i| i.op).collect();
    assert!(ops.contains(&IrOp::ListNew), "ops: {ops:?}");
    assert!(ops.iter().any(|op| matches!(op, IrOp::ListPush { .. })), "ops: {ops:?}");
    assert!(ops.iter().any(|op| matches!(op, IrOp::ListContains { .. })), "ops: {ops:?}");
    assert!(hook_ids(&out).is_empty(), "no host hooks: {:?}", hook_ids(&out));
    assert_eq!(verify_func(&out), Ok(()));
    eprintln!("F1NEGATIVE f1_rewritten=0 ops_stay=ListNew/ListPush/ListContains verify=Ok");
}

#[test]
fn server_map_row_rewrites_straight_line_method() {
    let shape = ShapeHash::new([9; 8]);
    let corpus = ServerMapCorpus::new(vec![ServerMapRow::new(
        1,
        shape,
        FixFamily::F1IndexedList,
        IrType::Bool,
    )]);
    let func = straight_line_list_func(shape);
    let (out, stats) = optimize_func(&func, &corpus);
    assert_eq!(stats.server_map_applied, Some(FixFamily::F1IndexedList));
    assert_eq!(stats.f1_ops_rewritten, 3);
    let hooks = hook_ids(&out);
    for hook in [
        HOOK_INDEXED_LIST_NEW,
        HOOK_INDEXED_LIST_PUSH,
        HOOK_INDEXED_LIST_CONTAINS,
    ] {
        assert!(hooks.contains(&hook), "hook {hook}: {hooks:?}");
    }
    assert!(!hooks.contains(&HOOK_INDEXED_LIST_INDEX_OF));
    assert!(!hooks.contains(&HOOK_INDEXED_LIST_LEN));
    let ops: Vec<IrOp> = out.blocks[0].insts.iter().map(|i| i.op).collect();
    assert!(!ops.iter().any(|op| matches!(
        op,
        IrOp::ListNew | IrOp::ListPush { .. } | IrOp::ListContains { .. }
    )), "list ops rewritten away: {ops:?}");
    assert_eq!(verify_func(&out), Ok(()));
    eprintln!("F1ROWMAP f1_rewritten=3 hooks={hooks:?} verify=Ok");
}

#[test]
fn mixed_directory_loads_java_and_class_in_sorted_order() {
    let dir = std::env::temp_dir().join(format!("mchyper-mmt-bundle-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("clean stale temp mod dir");
    }
    std::fs::create_dir_all(&dir).expect("create temp mod dir");
    std::fs::write(dir.join("a_pipe.java"), PIPE_DEMO_JAVA).expect("write java mod");
    std::fs::write(dir.join("b_network.class"), fixture_network_class())
        .expect("write class mod");
    std::fs::write(dir.join("ignore.txt"), b"not a mod").expect("write non-mod file");

    let mods = load_mod_path(&dir, &ServerMapCorpus::default()).expect("load mixed dir");
    let summary: Vec<String> = mods
        .iter()
        .map(|m| {
            format!(
                "{}:{:?}",
                m.descriptor.id,
                m.methods.first().map(|f| f.source_kind)
            )
        })
        .collect();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("clean stale temp mod dir");
    }

    assert_eq!(mods.len(), 2, "summary={summary:?}");
    assert_eq!(mods[0].descriptor.id, "pipe_demo");
    assert_eq!(
        mods[0].methods.first().map(|f| f.source_kind),
        Some(SourceKind::JavaSource)
    );
    assert_eq!(
        mods[1].methods.first().map(|f| f.source_kind),
        Some(SourceKind::ClassBytecode)
    );
    assert!(mods[1].methods.iter().any(|m| m.method_name == "walk"));
    eprintln!("F1DIR sorted={summary:?}");
}
