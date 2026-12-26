use crate::helpers::{compare, debug_options};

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
