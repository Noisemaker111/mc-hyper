//! Install declared Fabric classes lazily. They never join the speculative
//! class-initializer sweep. Any exception aborts the unpublished session.
use super::{ModBeTicker, PlatformClassIndex, names};
use std::{path::PathBuf, sync::Arc};

impl ModBeTicker {
    /// A direct Item without a registered BlockItem target cannot place a
    /// block, even if both registries happen to contain the same name.
    pub(crate) fn direct_placements(&self) -> std::collections::BTreeMap<String, Option<String>> {
        let rt = &self.runtime;
        rt.direct_items
            .iter()
            .map(|(name, item)| {
                let target = rt
                    .block_item_targets
                    .get(item)
                    .and_then(|block| rt.direct_blocks.get(block))
                    .cloned();
                (name.clone(), target)
            })
            .collect()
    }

    pub(crate) fn load_session_jars(
        &mut self,
        paths: &[PathBuf],
        discovered_fabric: bool,
    ) -> Result<(), String> {
        let mut application = Vec::new();
        let mut main = Vec::new();
        let mut server = Vec::new();
        for path in paths {
            let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
            let plan = if discovered_fabric {
                mchyper_mmt::dep_graph::selected_fabric_server(&bytes).map(Some)
            } else {
                mchyper_mmt::dep_graph::fabric_server(&bytes)
            };
            match plan.map_err(|err| format!("{}: {err}", path.display()))? {
                None => {
                    if let Err(err) = self.load_mod_jar_bytes(&bytes) {
                        eprintln!(
                            "vanilla session mod jar load failed {}: {err}",
                            path.display()
                        );
                    }
                }
                Some(plan) if plan.client_only => {}
                Some(plan) => {
                    application.push(path.clone());
                    main.extend(plan.main);
                    server.extend(plan.server);
                }
            }
        }
        if application.is_empty() {
            return Ok(());
        }
        self.loaded_jars += application.len();
        let (index, report) = PlatformClassIndex::from_fabric_jars(
            application,
            mchyper_jvmrt::platform_loader::FabricSide::Server,
        )?;
        let unexecuted: Vec<&str> = report
            .unexecuted_entrypoints()
            .map(|provider| provider.id.as_str())
            .collect();
        if !unexecuted.is_empty() {
            eprintln!(
                "fabric embedded lifecycle not executed for {} provider(s) (classes indexed only): {}",
                unexecuted.len(),
                unexecuted.join(", ")
            );
        }
        self.loader.set_application_index(Arc::new(index));
        if (!main.is_empty() || !server.is_empty())
            && let Some(table) = names::load("1.21.1")?
        {
            self.loader.set_intermediary(Arc::new(table));
        }
        for (method, owners) in [("onInitialize", main), ("onInitializeServer", server)] {
            for owner in owners {
                let mut run = || {
                    let receiver = self.loader.new_instance(&owner, &mut self.runtime)?;
                    self.loader.invoke_constructor(
                        receiver,
                        &owner,
                        "()V",
                        &[],
                        &mut self.runtime,
                    )?;
                    self.loader
                        .invoke_virtual(receiver, method, "()V", &[], &mut self.runtime)
                };
                run().map_err(|err| format!("{owner}.{method}()V: {err}"))?;
            }
        }
        Ok(())
    }
}

#[test]
#[ignore = "uses the verified intermediary jars from tools/registry-calls.ts"]
fn packaged_server_session() {
    let dir = PathBuf::from(std::env::var_os("MCHYPER_REGISTRY_JARS").unwrap());
    for (file, expected) in [
        ("full.jar", vec!["probe:other", "probe:switch"]),
        ("placeable.jar", vec!["probe:other", "probe:switch"]),
        ("reduced.jar", vec!["probe:other"]),
    ] {
        let mut ticker = ModBeTicker::new();
        ticker.load_session_jars(&[dir.join(file)], false).unwrap();
        let receipt = ticker.run_loaded_mod_initializers();
        assert_eq!(receipt.clinits_attempted, 0);
        let entries = ticker.registered_mod_entries_by_registry();
        assert_eq!(entries["minecraft:item"], expected);
        assert_eq!(
            entries.get("minecraft:block").map(Vec::as_slice),
            (file != "reduced.jar").then_some(&[String::from("probe:switch")][..])
        );
        assert_eq!(
            ticker.runtime.registry_writes.len(),
            expected.len() + usize::from(file != "reduced.jar")
        );
        let placements = ticker.direct_placements();
        assert_eq!(placements["probe:other"], None);
        if file != "reduced.jar" {
            assert_eq!(
                placements["probe:switch"].as_deref(),
                (file == "placeable.jar").then_some("probe:switch")
            );
        }
    }
    let mut broken = ModBeTicker::new();
    let err = broken
        .load_session_jars(&[dir.join("broken.jar")], false)
        .unwrap_err();
    assert!(err.contains("onInitialize"), "{err}");
    assert_eq!(
        broken.runtime.registry_writes,
        [("minecraft:item".to_owned(), "probe:other".to_owned())]
    );
    println!(
        "Server session matched plain, placeable and reduced providers and refused startup after one write"
    );
}

#[test]
#[ignore = "uses original Disenchanting Table and Fabric API jars and installed mapped game classes"]
fn original_fabric_block_placement_callback() {
    let pack = PathBuf::from(std::env::var_os("MCHYPER_FABRIC_PLACEMENT_PACK").unwrap());
    let game = PathBuf::from(std::env::var_os("MCHYPER_MAPPED_SERVER_JAR").unwrap());
    let paths = mchyper_mmt::dep_graph::discover_fabric_server_jars(&pack.join("mods")).unwrap();
    let libraries = pack.join("libraries");
    let mut dirs = vec![libraries.as_path(), game.parent().unwrap()];
    let jmods = mchyper_jvmrt::platform_loader::discover_jmods_dir();
    dirs.extend(jmods.as_deref());
    let mut ticker = ModBeTicker::for_game(mchyper_proto::version_adapter::SupportedProtocol::V1_21_1);
    ticker.set_platform_index(Arc::new(PlatformClassIndex::from_dirs(&dirs))).unwrap();
    ticker.bind_fabric_game_directory(&pack).unwrap();
    ticker.load_session_jars(&paths, true).unwrap();
    let id = "disenchanting_table:disenchanting_table";
    let placements = ticker.direct_placements();
    assert_eq!(placements.get(id).and_then(|value| value.as_deref()), Some(id),
        "source jars={paths:?}, placements={placements:?}");
    for (yaw, facing) in [(0.0, "north"), (90.0, "east"), (180.0, "south"), (270.0, "west")] {
        let selected = ticker.placement_state(id, yaw).unwrap().unwrap();
        assert_eq!(selected.properties, [("facing".to_owned(), facing.to_owned())]);
        let pos = mchyper_core::BlockPos::new(0, 90, 2);
        let record = ticker.new_block_entity_record(id, Some(selected.object), pos).unwrap().unwrap();
        use mchyper_world::nbt::{NbtList, NbtTag};
        assert_eq!(record.id, id);
        assert_eq!(record.pos, pos);
        assert_eq!(record.raw_compound.get("Progress"), Some(&NbtTag::Int(0)));
        assert_eq!(record.raw_compound.get("Items"), Some(&NbtTag::List(NbtList::empty(0))));
    }

    use mchyper_jvmrt::heap::{JValue, ObjHandle};
    for id in ["monolib:debug_block", "monolib:debug_item"] {
        let item = ObjHandle(ticker.runtime.direct_items[id]);
        let (loader, runtime) = (&mut ticker.loader, &mut ticker.runtime);
        assert_eq!(loader.invoke_virtual(item, "getDefaultMaxStackSize", "()I", &[], runtime),
            Ok(Some(JValue::I32(1))), "{id}");
    }
}
