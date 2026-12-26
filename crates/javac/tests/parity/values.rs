use sprocket_javac::CompileOptions;

use crate::basic::{FIELDS, OPS, TYPES};
use crate::helpers::{compare, debug_options, host_options, skip_if_release_unsupported};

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
