use crate::helpers::{compare, debug_options};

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
