//! Runs the plugins of this repository (built for wasm32-wasip2) in
//! OpenRAGE's real host.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Result, bail};
use openrage_plugins::{DirEntry, GameFiles, GameId, Host, Input, Limits, NoGame, Permission, Registry, View};

/// This repository.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Where the plugins are built.
fn built(id: &str) -> PathBuf {
    root().join("target/wasm32-wasip2/release").join(format!("{id}.wasm"))
}

/// Builds the plugins once and lays them out as plugin folders.
fn plugin_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = root();
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(&root)
            .args([
                "build",
                "--release",
                "--target",
                "wasm32-wasip2",
                // Where the .wasm files are picked up below, also when the
                // caller set CARGO_TARGET_DIR (e.g. a target folder shared
                // between checkouts).
                "--target-dir",
                "target",
                "-p",
                "strings",
                "-p",
                "gxt2-patch",
                "-p",
                "obj-tools",
                "-p",
                "hex-tools",
                "-p",
                "gta6-decompiler",
            ])
            .status()
            .expect("running cargo for the plugins");
        assert!(status.success(), "building the plugins failed (is the wasm32-wasip2 target installed?)");
        let out = std::env::temp_dir().join(format!("openrage-plugin-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        for (id, folder) in [
            ("strings", "examples/strings"),
            ("gxt2_patch", "examples/gxt2-patch"),
            ("obj_tools", "examples/obj-tools"),
            ("hex_tools", "examples/hex-tools"),
            ("gta6_decompiler", "gta6-decompiler"),
        ] {
            let dir = out.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::copy(root.join(folder).join("plugin.toml"), dir.join("plugin.toml")).unwrap();
            std::fs::copy(built(id), dir.join(format!("{id}.wasm"))).unwrap();
        }
        out
    })
}

fn registry(grants: &[(&str, &[Permission])]) -> Registry {
    let grants: HashMap<String, Vec<Permission>> = grants.iter().map(|(id, p)| (id.to_string(), p.to_vec())).collect();
    let reg = Registry::discover(&[plugin_dir().to_path_buf()], &grants);
    assert!(reg.broken.is_empty(), "{:?}", reg.broken);
    reg
}

fn host() -> Host {
    Host::new(Limits { memory: 256 << 20, time: Duration::from_secs(3) }).unwrap()
}

/// A game with two files.
struct FakeGame;

impl GameFiles for FakeGame {
    fn game(&self) -> Option<GameId> {
        Some(GameId::Rdr2)
    }
    fn read(&self, vpath: &str) -> Result<Vec<u8>> {
        match vpath {
            "a.rpf/x.txt" => Ok(b"from the game".to_vec()),
            _ => bail!("{vpath} not found"),
        }
    }
    fn list(&self, vpath: &str) -> Result<Vec<DirEntry>> {
        match vpath {
            "" => Ok(vec![DirEntry { name: "a.rpf".into(), is_dir: true, size: 0 }]),
            _ => bail!("{vpath} not found"),
        }
    }
    fn model(&self, vpath: &str) -> Result<openrage_plugins::Model> {
        let mesh = || openrage_plugins::Mesh {
            part: String::new(),
            positions: vec![0.0; 9],
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: vec![0, 1, 2],
            material: 0,
        };
        let material = openrage_plugins::Material {
            name: "m".into(),
            texture: String::new(),
            color: (1.0, 1.0, 1.0, 1.0),
            image: None,
        };
        // The handed file has one mesh, every other model two.
        let meshes = if vpath.ends_with("model.ydr") { vec![mesh()] } else { vec![mesh(), mesh()] };
        Ok(openrage_plugins::Model { meshes, materials: vec![material] })
    }
    fn xml(&self, vpath: &str) -> Result<String> {
        match vpath {
            "a.rpf/x.ymt" => Ok("<CPedModelInfo />".into()),
            _ => bail!("{vpath} is not a metadata file"),
        }
    }
}

#[test]
fn strings_previews_and_exports() {
    let reg = registry(&[("strings", &[])]);
    let plugin = reg.preview_for("x64.rpf/unknown.bin", Some(GameId::Gta5)).expect("fallback preview");
    let host = host();
    let component = host.compile(plugin).unwrap();
    let data = b"\x00\x01Hello plugin\x00\x02".to_vec();
    let outcome = host.preview(plugin, &component, Arc::new(NoGame), "x64.rpf/unknown.bin", &data);
    let preview = outcome.value.unwrap();
    assert_eq!(preview.info[0].key, "Strings");
    assert_eq!(preview.info[0].value, "1");
    assert!(matches!(&preview.view, Some(View::Text(t)) if t.contains("Hello plugin")), "{preview:?}");

    let (plugin, action) = reg.actions_for("a.ydr", None)[0];
    assert_eq!(action.id, "export");
    let inputs = [Input { vpath: "x64.rpf/a.ydr".into(), data, picked: false }];
    let out = host.run_action(plugin, &component, Arc::new(NoGame), "export", &inputs).value.unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].name, "a.ydr.strings.txt");
    assert_eq!(out[0].data, b"Hello plugin\n");
    let unknown = host.run_action(plugin, &component, Arc::new(NoGame), "nope", &inputs).value;
    assert!(unknown.is_err());
}

#[test]
fn gxt2_patch_applies_an_oxt_file() {
    let host = host();
    let reg = registry(&[("gxt2-patch", &[Permission::WriteMods])]);
    let plugin = reg.get("gxt2-patch").unwrap();
    assert!(plugin.enabled());
    let component = host.compile(plugin).unwrap();
    // A table with two entries: 0x10 "Ten" and 0x20 "Twenty".
    let mut table = b"2TXG".to_vec();
    table.extend(2u32.to_le_bytes());
    let start = 8 + 16 + 8u32;
    for (hash, offset) in [(0x10u32, start), (0x20, start + 4)] {
        table.extend(hash.to_le_bytes());
        table.extend(offset.to_le_bytes());
    }
    table.extend(b"2TXG");
    table.extend((start + 11).to_le_bytes());
    table.extend(b"Ten\0Twenty\0");
    let inputs = [
        Input {
            vpath: "update/update.rpf/x64/data/lang/american_rel.rpf/global.gxt2".into(),
            data: table,
            picked: false,
        },
        Input {
            vpath: "patch.oxt".into(),
            data: b"Version 2 30\n{\n\t0x00000020 = Zwanzig\n\t0x00000030 = New\n}\n".to_vec(),
            picked: true,
        },
    ];
    let outcome = host.run_action(plugin, &component, Arc::new(FakeGame), "apply", &inputs);
    assert!(outcome.value.unwrap().is_empty());
    assert_eq!(
        outcome.log[0].message,
        "update/update.rpf/x64/data/lang/american_rel.rpf/global.gxt2: 1 changed, 1 added"
    );
    assert_eq!(outcome.writes.len(), 1);
    let out = &outcome.writes[0].data;
    assert_eq!(&out[..8], b"2TXG\x03\x00\x00\x00");
    let text = String::from_utf8_lossy(out);
    assert!(text.contains("Ten\0Zwanzig\0New\0"), "{text:?}");
}

#[test]
fn obj_files_are_shown_as_models() {
    let host = host();
    let reg = registry(&[("obj-tools", &[Permission::WriteMods])]);
    let obj = reg.preview_for("dir/house.OBJ", None).unwrap();
    assert_eq!(obj.manifest.id, "obj-tools");
    let component = host.compile(obj).unwrap();
    let text = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nusemtl wall\nf 1 2 3\n";
    let preview = host.preview(obj, &component, Arc::new(NoGame), "dir/house.obj", text).value.unwrap();
    match preview.view {
        Some(View::Model(m)) => {
            assert_eq!(m.meshes.len(), 1);
            assert_eq!(m.materials[0].name, "wall");
        }
        other => panic!("expected a model, got {other:?}"),
    }
}

#[test]
fn tools_compute_their_window_from_the_fields() {
    let host = host();
    let reg = registry(&[("hex-tools", &[])]);
    let plugin = reg.get("hex-tools").unwrap();
    let tool = plugin.manifest.tool("numbers").expect("the number converter");
    assert_eq!(tool.fields.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["value", "as"]);
    let component = host.compile(plugin).unwrap();
    let values = |v: &str| vec![("value".to_owned(), v.to_owned()), ("as".to_owned(), "auto".to_owned())];
    let result = host.run_tool(plugin, &component, Arc::new(NoGame), "numbers", &values("0x1F")).value.unwrap();
    let Some(View::Table(table)) = result.view else { panic!("a table: {result:?}") };
    assert!(table.rows.iter().any(|r| r[0] == "Decimal" && r[1] == "31"), "{:?}", table.rows);
    // A name: its RAGE hash, as the game stores it (`openrage search adder` agrees).
    let name = host.run_tool(plugin, &component, Arc::new(NoGame), "numbers", &values("adder")).value.unwrap();
    let Some(View::Table(table)) = name.view else { panic!("a table: {name:?}") };
    assert!(table.rows.iter().any(|r| r[0] == "joaat (RAGE hash)" && r[1] == "0xB779A091"), "{:?}", table.rows);
    // The plugin's own errors reach the window; unknown tools are refused.
    let wrong = vec![("value".to_owned(), "hello".to_owned()), ("as".to_owned(), "integer".to_owned())];
    assert!(host.run_tool(plugin, &component, Arc::new(NoGame), "numbers", &wrong).value.is_err());
    let e = host.run_tool(plugin, &component, Arc::new(NoGame), "nope", &values("1")).value.unwrap_err();
    assert!(format!("{e:#}").contains("no tool"), "{e:#}");
}

#[test]
fn every_plugin_is_a_valid_component() {
    let host = host();
    for id in ["strings", "gxt2_patch", "obj_tools", "hex_tools", "gta6_decompiler"] {
        let wasm = plugin_dir().join(id).join(format!("{id}.wasm"));
        host.validate(&std::fs::read(wasm).unwrap()).unwrap();
    }
}

#[test]
fn every_plugin_is_found_and_compiles() {
    let host = host();
    let reg = registry(&[
        ("strings", &[]),
        ("gxt2-patch", &[Permission::WriteMods]),
        ("obj-tools", &[Permission::WriteMods]),
        ("hex-tools", &[]),
        ("gta6-decompiler", &[Permission::ReadGame]),
    ]);
    for id in ["strings", "gxt2-patch", "obj-tools", "hex-tools", "gta6-decompiler"] {
        let plugin = reg.get(id).unwrap_or_else(|| panic!("{id} found"));
        assert!(plugin.enabled(), "{id}");
        host.compile(plugin).unwrap();
    }
}

#[test]
fn the_decompiler_takes_gta_vi_scripts() {
    let host = host();
    let reg = registry(&[("gta6-decompiler", &[Permission::ReadGame])]);
    let plugin = reg.preview_for("x64/story000_script.rpf/main.#script", None).expect("a preview for .#script");
    assert_eq!(plugin.manifest.id, "gta6-decompiler");
    assert!(reg.preview_for("main.script", None).is_none(), "only GTA VI's `#script`");
    let component = host.compile(plugin).unwrap();
    let game: Arc<dyn GameFiles> = Arc::new(FakeGame);
    let e = host.preview(plugin, &component, game.clone(), "main.#script", b"not a script").value.unwrap_err();
    assert!(format!("{e:#}").contains("not a GTA VI script"), "{e:#}");
    let (_, action) = reg.actions_for("main.#script", None)[0];
    assert_eq!(action.id, "export");
    let inputs = [Input { vpath: "main.#script".into(), data: b"junk".to_vec(), picked: false }];
    let e = host.run_action(plugin, &component, game, "export", &inputs).value.unwrap_err();
    assert!(format!("{e:#}").contains("no GTA VI script among the files"), "{e:#}");
}
