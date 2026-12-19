//! Compare the server loader against stock Java, with the same compiled
//! caller using reflection-only declarations or an executable enum provider.
use super::*;
use std::path::PathBuf;
use std::process::Command;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires MCHYPER_JDK (21+) and optionally MCHYPER_ENUM_GAME"]
fn enum_provider_matches_java() {
    let home = PathBuf::from(std::env::var_os("MCHYPER_JDK").unwrap());
    let dir = std::env::temp_dir().join(format!("mc-enums-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let _cleanup = Scratch(dir.clone());
    let tool = |name: &str| {
        let mut command = Command::new(
            home.join("bin")
                .join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
        );
        command.current_dir(&dir);
        command
    };
    let game = std::env::var_os("MCHYPER_ENUM_GAME").map(PathBuf::from);
    let mut source = String::from(
        r#"
public class EnumCalls {
    static int writes;
    enum Choice {
        RED(13), GREEN(25) { int code() { return super.code() + 4; } };
        final int n;
        Choice(int n) { this.n = n; writes++; }
        int code() { return n; }
        static final Choice ALIAS = RED;
    }
    enum Other { RED, BLUE }
    static class Ordinary { static int value = 8; }
    static class Missing { static int value = 40; }
    public static int missing() {
        writes += 2;
        int result = Missing.value;
        writes += 100;
        return result;
    }
    enum Broken {
        ONE;
        static { if (++writes > 0) throw new IllegalArgumentException(); }
    }
    public static int read() {
        Choice[] choices = Choice.values();
        if (choices.length != 2 || choices[0] != Choice.RED) return -1;
        choices[0] = Choice.GREEN;
        if (Choice.values()[0] != Choice.RED || Choice.valueOf("GREEN") != Choice.GREEN) return -2;
        if (Choice.GREEN.ordinal() != 1 || !Choice.GREEN.name().equals("GREEN")) return -3;
        if (Choice.RED.equals(Other.RED) || Other.class.getEnumConstants()[1] != Other.BLUE) return -4;
        if (EnumCalls.class.getEnumConstants() != null) return -5;
        try { Choice.valueOf("ALIAS"); return -6; } catch (IllegalArgumentException expected) {}
        return Choice.RED.code() * 100 + Choice.GREEN.code() + writes;
    }
    public static int broken() {
        try { Broken first = Broken.ONE; return -7; } catch (ExceptionInInitializerError expected) {
            if (!(expected.getCause() instanceof IllegalArgumentException)) return -12;
        }
        try { Broken second = Broken.ONE; return -8; } catch (NoClassDefFoundError expected) {}
        return writes;
    }
    public static void main(String[] args) {
        System.out.println(read());
        System.out.println(broken());
        // GAME_CALL
        try { missing(); throw new AssertionError(); }
        catch (NoClassDefFoundError expected) {
            if (writes != 5) throw new AssertionError(writes);
        }
    }
    // GAME_BODY
}
"#,
    );
    if game.is_some() {
        source = source
            .replace("// GAME_CALL", "System.out.println(game());")
            .replace(
                "// GAME_BODY",
                r#"
    public static int game() {
        var row = net.minecraft.world.item.CreativeModeTab.Row.BOTTOM;
        var strategies = net.minecraft.util.ByIdMap.OutOfBoundsStrategy.values();
        if (row != net.minecraft.world.item.CreativeModeTab.Row.valueOf("BOTTOM")) return -9;
        if (strategies[0] != net.minecraft.util.ByIdMap.OutOfBoundsStrategy.ZERO) return -10;
        strategies[0] = null;
        if (net.minecraft.util.ByIdMap.OutOfBoundsStrategy.values()[0] == null) return -11;
        return row.ordinal() * 100 + strategies.length;
    }
"#,
            );
    }
    std::fs::write(dir.join("EnumCalls.java"), source).unwrap();
    let mut paths = vec![dir.clone()];
    paths.extend(game.iter().cloned());
    let cp = std::env::join_paths(&paths).unwrap();
    assert!(
        tool("javac")
            .args(["--release", "21", "-proc:none", "-cp"])
            .arg(&cp)
            .arg("EnumCalls.java")
            .status()
            .unwrap()
            .success()
    );
    // A compiled read must fail at the same point if the provider disappears.
    std::fs::remove_file(dir.join("EnumCalls$Missing.class")).unwrap();
    let stock = tool("java")
        .arg("-cp")
        .arg(&cp)
        .arg("EnumCalls")
        .output()
        .unwrap();
    assert!(
        stock.status.success(),
        "{}",
        String::from_utf8_lossy(&stock.stderr)
    );
    let mut methods = vec![("read", 1331), ("broken", 3)];
    if game.is_some() {
        methods.push(("game", 103));
    }
    let expected: Vec<i32> = String::from_utf8(stock.stdout)
        .unwrap()
        .lines()
        .map(|line| line.parse().unwrap())
        .collect();
    assert_eq!(
        expected,
        methods.iter().map(|(_, v)| *v).collect::<Vec<_>>()
    );
    let mut jar = tool("jar");
    jar.args(["cf", "enums.jar"]);
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("EnumCalls$")
        {
            jar.arg(entry.file_name());
        }
    }
    assert!(jar.status().unwrap().success());
    let mut jars = vec![dir.join("enums.jar")];
    jars.extend(game);
    let index = Arc::new(PlatformClassIndex::from_jars(jars));
    let base = Arc::new(PlatformClassIndex::from_jars(vec![
        home.join("jmods/java.base.jmod"),
    ]));
    for native in [false, true] {
        let mut loader = ModClassLoader::new();
        mchyper_jvmrt::mod_shims::register_default_mod_shims(&mut loader);
        if native {
            loader.set_native_executor(Box::new(CraneliftClassloaderExecutor::new()));
        }
        loader.set_platform_index(base.clone());
        loader.set_declaration_index(index.clone());
        loader
            .define_class_bytes(&std::fs::read(dir.join("EnumCalls.class")).unwrap())
            .unwrap();
        assert!(!loader.ensure_class_loaded("EnumCalls$Choice"));
        loader.set_enum_index(index.clone());
        assert!(!loader.ensure_class_loaded("EnumCalls$Ordinary"));
        let mut rt = McRuntime::new();
        for (method, value) in &methods {
            let got = loader.invoke_static("EnumCalls", method, "()I", &[], &mut rt);
            assert_eq!(
                got,
                Ok(Some(JValue::I32(*value))),
                "native={native} method={method}"
            );
        }
        let before = loader.native_exec_stats();
        let error = loader
            .invoke_static("EnumCalls", "missing", "()I", &[], &mut rt)
            .unwrap_err();
        assert!(
            error.to_string().contains("EnumCalls$Missing"),
            "native={native} {error:?}"
        );
        assert_eq!(
            loader.get_static("EnumCalls", "writes"),
            Some(JValue::I32(5))
        );
        if native {
            assert!(before.1 > 0);
            assert!(
                loader.native_exec_stats().1 > before.1,
                "missing provider must exercise native getstatic"
            );
        }
        eprintln!(
            "native={native} Java={expected:?} counters={:?}",
            loader.native_exec_stats()
        );
    }
}
