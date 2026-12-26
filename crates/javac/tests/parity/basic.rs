use crate::helpers::{compare, debug_options, host_options};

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

pub(crate) const FIELDS: &str = r#"public class Fields {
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

pub(crate) const OPS: &str = r#"public class Ops {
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

pub(crate) const TYPES: &str = r#"public class Types {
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
