use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sprocket_javac::{CompileOptions, Source, compile, compile_source};

/// Byte-for-byte parity is pinned to OpenJDK 21+ class-file layout. JDK 17
/// orders string-concat bootstrap constants differently.
const MIN_PARITY_JDK: u32 = 21;

fn jdk_binary(directory: &Path, name: &str) -> PathBuf {
    directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn find_javac() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SPROCKET_JAVAC") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(path) = std::env::var_os("JAVA_HOME") {
        let candidate = jdk_binary(&Path::new(&path).join("bin"), "javac");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let root = Path::new(&home).join(".sprocket").join("jdk");
        if let Ok(default) = fs::read_to_string(root.join("default")) {
            let candidate = jdk_binary(&root.join(default.trim()).join("bin"), "javac");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let candidate = jdk_binary(&entry.path().join("bin"), "javac");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let output = Command::new("javac").arg("-version").output().ok()?;
    if output.status.success() {
        Some(PathBuf::from("javac"))
    } else {
        None
    }
}

fn javac_release(javac: &Path) -> u32 {
    let output = Command::new(javac)
        .arg("-version")
        .output()
        .expect("failed to run javac -version");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = text
        .split_whitespace()
        .nth(1)
        .expect("unexpected javac -version output");
    let version = version.strip_prefix("1.").unwrap_or(version);
    version
        .split('.')
        .next()
        .and_then(|part| part.parse().ok())
        .expect("failed to parse javac release")
}

fn host_options(debug_info: bool, parameters: bool) -> CompileOptions {
    let release = find_javac().map(|javac| javac_release(&javac));
    CompileOptions {
        release,
        debug_info,
        parameters,
    }
}

fn skip_if_release_unsupported(release: u32) -> bool {
    let Some(javac) = find_javac() else {
        eprintln!("skipping release {release} parity test: javac not found");
        return true;
    };
    let host_release = javac_release(&javac);
    if host_release < release {
        eprintln!(
            "skipping release {release} parity test: javac {host_release} does not support it"
        );
        return true;
    }
    false
}

fn javap_path(javac: &Path) -> Option<PathBuf> {
    let javap = format!("javap{}", std::env::consts::EXE_SUFFIX);
    let candidate = if javac.is_absolute() {
        javac.with_file_name(javap)
    } else {
        PathBuf::from(javap)
    };
    candidate.is_file().then_some(candidate)
}

fn compare(name: &str, source: &str, options: &CompileOptions, javac_args: &[&str]) {
    let Some(javac) = find_javac() else {
        eprintln!("skipping {name}: javac not found");
        return;
    };
    let host_release = javac_release(&javac);
    if host_release < MIN_PARITY_JDK {
        eprintln!(
            "skipping {name}: JDK {MIN_PARITY_JDK}+ required for byte parity (found {host_release})"
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let source_path = temp.path().join(format!("{name}.java"));
    fs::write(&source_path, source).unwrap();
    let out_dir = temp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let mut command = Command::new(&javac);
    command.arg("-d").arg(&out_dir);
    for arg in javac_args {
        command.arg(arg);
    }
    command.arg(&source_path);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "javac failed for {name}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let result = compile_source(&format!("{name}.java"), source, options);
    assert!(
        result.ok(),
        "our compiler failed for {name}: {:?}",
        result.diagnostics
    );
    assert_eq!(result.classes.len(), 1, "expected one class for {name}");
    let our = &result.classes[0];
    let expected_path = out_dir.join(our.path());
    let expected = fs::read(&expected_path)
        .unwrap_or_else(|error| panic!("missing javac class {}: {error}", expected_path.display()));
    if our.bytes != expected {
        eprintln!(
            "MISMATCH {name}: ours {} bytes, javac {} bytes",
            our.bytes.len(),
            expected.len()
        );
        let limit = our.bytes.len().min(expected.len());
        let mut first = None;
        for index in 0..limit {
            if our.bytes[index] != expected[index] {
                first = Some(index);
                break;
            }
        }
        eprintln!("first diff: {:?}", first);
        if let Some(index) = first {
            let start = index.saturating_sub(8);
            let end_ours = (index + 24).min(our.bytes.len());
            let end_expected = (index + 24).min(expected.len());
            eprintln!("ours: {:02x?}", &our.bytes[start..end_ours]);
            eprintln!("java: {:02x?}", &expected[start..end_expected]);
        }
        let ours_path = temp.path().join("ours.class");
        let expected_copy = temp.path().join("expected.class");
        fs::write(&ours_path, &our.bytes).unwrap();
        fs::write(&expected_copy, &expected).unwrap();
        if let Some(javap) = javap_path(&javac) {
            for (label, path) in [("OURS", &ours_path), ("JAVAC", &expected_copy)] {
                let output = Command::new(&javap)
                    .args(["-v", "-p"])
                    .arg(path)
                    .output()
                    .unwrap();
                eprintln!(
                    "==== {label} javap ====\n{}",
                    String::from_utf8_lossy(&output.stdout)
                );
            }
        }
        panic!("class file mismatch for {name}");
    }
}

const HELLO: &str = r#"public class Hello {
    public static void main(String[] args) {
        System.out.println("Hello, world!");
    }
}
"#;

const CALC: &str = r#"package demo;

public class Calc {
    private final int base;

    public Calc(int base) {
        this.base = base;
    }

    public int add(int x) {
        int result = base + x;
        return result;
    }

    public static int twice(int x) {
        return x * 2;
    }
}
"#;

const FIELDS: &str = r#"public class Fields {
    static int count = 0;
    private int value;
    public static final int LIMIT = 10;

    public Fields() {
        this.value = 5;
    }

    public Fields(int value) {
        this.value = value;
    }

    public int get() {
        return value;
    }

    public void set(int value) {
        this.value = value;
        count = count + 1;
    }

    public static int getCount() {
        return count;
    }
}
"#;

const OPS: &str = r#"public class Ops {
    public static int add(int a, int b) {
        return a + b;
    }
    public static int calc(int a, int b) {
        int x = a + b * 2;
        if (x > 10) {
            x = x - 1;
        } else {
            x = x + 1;
        }
        return x;
    }
    public static int loop(int n) {
        int sum = 0;
        for (int i = 0; i < n; i++) {
            sum += i;
        }
        return sum;
    }
    public static void main(String[] args) {
        int result = add(1, 2);
        System.out.println(result);
    }
}
"#;

const TYPES: &str = r#"public class Types {
    public static long addLong(long a, long b) {
        return a + b;
    }
    public static double half(double x) {
        return x / 2.0;
    }
    public static boolean positive(int x) {
        return x > 0;
    }
    public static int max(int a, int b) {
        if (a > b) {
            return a;
        }
        return b;
    }
    public static void greet(String name) {
        System.out.println("Hello, " + name);
    }
}
"#;

const LOOPS: &str = r#"public class Loops {
    public static int sumTo(int n) {
        int sum = 0;
        int i = 0;
        while (i <= n) {
            sum += i;
            i++;
        }
        return sum;
    }
    public static int doSum(int n) {
        int sum = 0;
        do {
            sum += n;
            n--;
        } while (n > 0);
        return sum;
    }
}
"#;

const BOOL_STUFF: &str = r#"public class BoolStuff {
    public static boolean less(int a, int b) {
        return a < b;
    }
    public static boolean notZero(int x) {
        return x != 0;
    }
    public static boolean both(int a, int b) {
        return a > 0 && b > 0;
    }
    public static int ternary(int x) {
        return x > 0 ? x : -x;
    }
    public static void branches(int x) {
        if (x == 0) {
            System.out.println("zero");
        }
        System.out.println(x);
    }
    public static char first(String s) {
        return s.charAt(0);
    }
}
"#;

const LOCALS: &str = r#"public class Locals {
    public static int f(int a, int b) {
        int c = a + b;
        if (c > 0) {
            int d = c * 2;
            c = d;
        }
        int e = c + 1;
        return e;
    }
}
"#;

const ORDER: &str = r#"public class Order {
    public int first() { return 1; }
    public Order() {}
    public int second() { return 2; }
}
"#;

const NO_CTOR: &str = r#"public class NoCtor {
    int x = 3;
    public int get() { return x; }
}
"#;

fn debug_options() -> CompileOptions {
    host_options(true, true)
}

#[test]
fn hello_parity_debug() {
    compare("Hello", HELLO, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn hello_parity_default() {
    compare("Hello", HELLO, &host_options(false, false), &[]);
}

#[test]
fn calc_parity_debug() {
    compare("Calc", CALC, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn fields_parity_debug() {
    compare("Fields", FIELDS, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn ops_parity_debug() {
    compare("Ops", OPS, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn types_parity_debug() {
    compare("Types", TYPES, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn loops_parity_debug() {
    compare("Loops", LOOPS, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn bool_stuff_parity_debug() {
    compare(
        "BoolStuff",
        BOOL_STUFF,
        &debug_options(),
        &["-g", "-parameters"],
    );
}

#[test]
fn locals_parity_debug() {
    compare("Locals", LOCALS, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn order_parity_debug() {
    compare("Order", ORDER, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn no_ctor_parity_debug() {
    compare("NoCtor", NO_CTOR, &debug_options(), &["-g", "-parameters"]);
}

const POINT: &str = r#"public class Point {
    private int x;
    private int y;
    public Point(int x, int y) {
        this.x = x;
        this.y = y;
    }
    public int sum() {
        return x + y;
    }
    public static void main(String[] args) {
        Point p = new Point(1, 2);
        System.out.println(p.sum());
    }
}
"#;

const CONSTANTS: &str = r#"public class Constants {
    public static final boolean FLAG = true;
    public static final char CH = 'A';
    public static final long BIG = 1234567890123L;
    public static final float PI = 3.5f;
    public static final double E = 2.5;
    public static final String NAME = "sprocket";
    public static int value() { return 42; }
}
"#;

const OPS2: &str = r#"public class Ops2 {
    public static boolean either(int a, int b) {
        return a > 0 || b > 0;
    }
    public static boolean negate(boolean b) {
        return !b;
    }
    public static boolean notEqual(int a, int b) {
        return a != b;
    }
    public static int bits(int x) {
        return (x & 255) | (x << 2) ^ ~x;
    }
    public static byte toByte(int x) {
        return (byte) x;
    }
    public static long widen(int x) {
        return x;
    }
    public static int narrow(long x) {
        return (int) x;
    }
    public static boolean eqRef(String a, String b) {
        return a == b;
    }
    public static boolean nullCheck(String a) {
        return a != null;
    }
}
"#;

const MATH_OPS: &str = r#"public class MathOps {
    public static int f(int x) {
        x += 1;
        x -= 2;
        x *= 3;
        x /= 2;
        return x;
    }
    public static int g(int x) {
        return x % 3 + x / 2 - x * 4;
    }
    public static int h(int x) {
        return -x + +x;
    }
    public static long l(long a, long b) {
        return a * b - a / b;
    }
    public static double d(double a, double b) {
        return a * b + a / b - a % b;
    }
    public static float fl(float a, float b) {
        return a + b;
    }
}
"#;

const STRINGS: &str = r#"public class Strings {
    public static int len(String s) {
        return s.length();
    }
    public static boolean same(String a, String b) {
        return a.equals(b);
    }
    public static String sub(String s, int start, int end) {
        return s.substring(start, end);
    }
    public static void join(int a, long b, char c, String d) {
        System.out.println("a=" + a + " b=" + b + " c=" + c + " d=" + d);
    }
}
"#;

#[test]
fn point_parity_debug() {
    compare("Point", POINT, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn constants_parity_debug() {
    compare(
        "Constants",
        CONSTANTS,
        &debug_options(),
        &["-g", "-parameters"],
    );
}

#[test]
fn ops2_parity_debug() {
    compare("Ops2", OPS2, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn math_ops_parity_debug() {
    compare(
        "MathOps",
        MATH_OPS,
        &debug_options(),
        &["-g", "-parameters"],
    );
}

#[test]
fn strings_parity_debug() {
    compare("Strings", STRINGS, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn types_parity_parameters_only() {
    let options = host_options(false, true);
    compare("Types", TYPES, &options, &["-parameters"]);
}

#[test]
fn fields_parity_debug_only() {
    let options = host_options(true, false);
    compare("Fields", FIELDS, &options, &["-g"]);
}

#[test]
fn ops_parity_default() {
    compare("Ops", OPS, &host_options(false, false), &[]);
}

#[test]
fn types_parity_release_21() {
    if skip_if_release_unsupported(21) {
        return;
    }
    let options = CompileOptions {
        release: Some(21),
        debug_info: true,
        parameters: true,
    };
    compare(
        "Types",
        TYPES,
        &options,
        &["--release", "21", "-g", "-parameters"],
    );
}

#[test]
fn point_parity_release_17() {
    if skip_if_release_unsupported(17) {
        return;
    }
    let options = CompileOptions {
        release: Some(17),
        debug_info: false,
        parameters: true,
    };
    compare(
        "Point",
        POINT,
        &options,
        &["--release", "17", "-parameters"],
    );
}

const CONTROL: &str = r#"public class Control {
    public static int classify(int x) {
        if (x < 0) {
            return -1;
        } else if (x == 0) {
            return 0;
        } else {
            return 1;
        }
    }
    public static boolean eitherCond(int a, int b) {
        if (a > 0 || b > 0) {
            return true;
        }
        return false;
    }
    public static int nested(int n) {
        int total = 0;
        for (int i = 0; i < n; i++) {
            if (i % 2 == 0) {
                continue;
            }
            for (int j = 0; j < i; j++) {
                if (j > 3) {
                    break;
                }
                total += j;
            }
        }
        return total;
    }
}
"#;

const INIT: &str = r#"public class Init {
    static int s;
    int x;
    static {
        s = 5;
    }
    {
        x = 2;
    }
    public Init() {
        this(3);
    }
    public Init(int x) {
        this.x = x;
    }
    public int sum() {
        return s + x;
    }
}
"#;

const EXPRS: &str = r#"public class Exprs {
    public static long condLong(long a, long b) {
        return a > b ? a : b;
    }
    public static double condDouble(double a, double b) {
        return a <= b ? a : b;
    }
    public static int shifts(int x) {
        return (x << 3) | (x >>> 1) | (x >> 2);
    }
    public static boolean cmpLong(long a, long b) {
        return a < b;
    }
    public static boolean cmpDouble(double a, double b) {
        return a >= b;
    }
    public static int chars(char c) {
        return c + 1;
    }
    public static int boolToInt(boolean b) {
        return b ? 1 : 0;
    }
    public static int inv(int x) {
        return ~x;
    }
    public static long lng(long a, long b) {
        return a / b + a % b;
    }
    public static int castRound(double d) {
        return (int) d;
    }
    public static float fcast(int x) {
        return (float) x;
    }
}
"#;

#[test]
fn control_parity_debug() {
    compare("Control", CONTROL, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn init_parity_debug() {
    compare("Init", INIT, &debug_options(), &["-g", "-parameters"]);
}

#[test]
fn exprs_parity_debug() {
    compare("Exprs", EXPRS, &debug_options(), &["-g", "-parameters"]);
}

fn compare_multi(files: &[(&str, &str)], options: &CompileOptions, javac_args: &[&str]) {
    let Some(javac) = find_javac() else {
        eprintln!("skipping multi: javac not found");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let out_dir = temp.path().join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let mut command = Command::new(&javac);
    command.arg("-d").arg(&out_dir);
    for arg in javac_args {
        command.arg(arg);
    }
    let mut sources = Vec::new();
    for (name, source) in files {
        let path = temp.path().join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, source).unwrap();
        command.arg(&path);
        sources.push(Source::new(*name, *source));
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "javac failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let result = compile(&sources, options);
    assert!(result.ok(), "our compiler failed: {:?}", result.diagnostics);
    assert!(!result.classes.is_empty());
    for class in &result.classes {
        let expected_path = out_dir.join(class.path());
        let expected = fs::read(&expected_path).unwrap_or_else(|error| {
            panic!("missing javac class {}: {error}", expected_path.display())
        });
        if class.bytes != expected {
            let limit = class.bytes.len().min(expected.len());
            let first = (0..limit).find(|&i| class.bytes[i] != expected[i]);
            eprintln!(
                "MISMATCH {}: ours {} javac {} first {:?}",
                class.internal_name,
                class.bytes.len(),
                expected.len(),
                first
            );
            if let Some(index) = first {
                let start = index.saturating_sub(8);
                eprintln!(
                    "ours: {:02x?}",
                    &class.bytes[start..(index + 24).min(class.bytes.len())]
                );
                eprintln!(
                    "java: {:02x?}",
                    &expected[start..(index + 24).min(expected.len())]
                );
            }
            let ours_path = temp.path().join("ours.class");
            let expected_path2 = temp.path().join("expected.class");
            fs::write(&ours_path, &class.bytes).unwrap();
            fs::write(&expected_path2, &expected).unwrap();
            if let Some(javap) = javap_path(&javac) {
                for (label, path) in [("OURS", &ours_path), ("JAVAC", &expected_path2)] {
                    let output = Command::new(&javap)
                        .args(["-v", "-p"])
                        .arg(path)
                        .output()
                        .unwrap();
                    eprintln!(
                        "==== {label} javap ====\n{}",
                        String::from_utf8_lossy(&output.stdout)
                    );
                }
            }
            panic!("class file mismatch for {}", class.internal_name);
        }
    }
    let expected_count = walkdir_count(&out_dir);
    assert_eq!(result.classes.len(), expected_count);
}

fn walkdir_count(dir: &Path) -> usize {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                stack.push(entry.unwrap().path());
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("class") {
            count += 1;
        }
    }
    count
}

const BASE: &str = r#"package animals;

public class Base {
    protected int base;
    public Base() {
        this.base = 1;
    }
    public Base(int v) {
        this.base = v;
    }
    public int get() {
        return base;
    }
}
"#;

const DERIVED: &str = r#"package animals;

public class Derived extends Base {
    public Derived() {
        super(2);
    }
    public Derived(int v) {
        super(v);
    }
    public int twice() {
        return get() * 2;
    }
    public int baseValue() {
        return super.get() + base;
    }
    public static void main(String[] args) {
        Derived d = new Derived();
        System.out.println(d.twice());
    }
}
"#;

#[test]
fn derived_parity_debug() {
    compare_multi(
        &[("Base.java", BASE), ("Derived.java", DERIVED)],
        &debug_options(),
        &["-g", "-parameters"],
    );
}

const ARRAYS1: &str = r#"public class Arrays1 {
    public static int sum(int[] a) {
        int s = 0;
        for (int i = 0; i < a.length; i++) {
            s += a[i];
        }
        return s;
    }
    public static int[] make(int n) {
        int[] a = new int[n];
        a[0] = 7;
        return a;
    }
    public static int fixed() {
        int[] a = new int[]{1, 2, 3};
        return a[0] + a[1];
    }
    public static void main(String[] args) {
        int[] a = new int[3];
        a[1] = 5;
        System.out.println(sum(a));
    }
}
"#;

#[test]
fn arrays1_parity_debug() {
    compare("Arrays1", ARRAYS1, &debug_options(), &["-g", "-parameters"]);
}

const ARRAYS2: &str = r#"public class Arrays2 {
    public static int shorthand() {
        int[] a = {4, 5, 6};
        return a[2];
    }
    public static String pick() {
        String[] names = new String[]{"a", "b"};
        return names[1];
    }
    public static int booleans(boolean flag) {
        boolean[] values = new boolean[2];
        values[0] = flag;
        return values[0] ? 1 : 0;
    }
}
"#;

#[test]
fn arrays2_parity_debug() {
    compare("Arrays2", ARRAYS2, &debug_options(), &["-g", "-parameters"]);
}

const INSTANCEOF: &str = r#"public class Instanceof {
    public static int check(Object value) {
        if (value instanceof String) {
            return 1;
        }
        if (value instanceof int[]) {
            return 2;
        }
        return 0;
    }
    public static boolean isString(Object value) {
        return value instanceof String;
    }
}
"#;

#[test]
fn instanceof_parity_debug() {
    compare(
        "Instanceof",
        INSTANCEOF,
        &debug_options(),
        &["-g", "-parameters"],
    );
}

const CONSTANTS2: &str = r#"public class Constants2 {
    public static final int SUM = 1 + 2 * 3;
    public static final int SHIFT = (1 << 4) | 3;
    public static final long BIG = 10000000000L + 7L;
    public static final double D = 1.5 + 2.25;
    public static final float F = 1.5f * 2.0f;
    public static final String TEXT = "hello " + "world";
    public static final boolean YES = 3 > 2 && 1 != 0;
    public static final char LETTER = 'A' + 1;
    public static int value() { return SUM + SHIFT; }
}
"#;

#[test]
fn constants2_parity_debug() {
    compare(
        "Constants2",
        CONSTANTS2,
        &debug_options(),
        &["-g", "-parameters"],
    );
}
