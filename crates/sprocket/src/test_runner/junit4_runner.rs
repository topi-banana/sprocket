pub(super) const JUNIT4_RUNNER_SOURCE: &str = r#"
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;
import org.junit.runner.Description;
import org.junit.runner.JUnitCore;
import org.junit.runner.Request;
import org.junit.runner.Result;
import org.junit.runner.notification.Failure;
import org.junit.runner.notification.RunListener;

public class SprocketJUnit4Runner {
    static int passed = 0;
    static int failed = 0;
    static int ignored = 0;
    static final Set<Description> failures = new HashSet<>();
    static long start = System.nanoTime();

    public static void main(String[] args) throws Exception {
        JUnitCore core = new JUnitCore();
        core.addListener(new RunListener() {
            @Override
            public void testStarted(Description description) {
                System.out.print("test " + description.getDisplayName() + " ... ");
            }

            @Override
            public void testFailure(Failure failure) {
                Description description = failure.getDescription();
                failures.add(description);
                System.out.println("FAILED");
                System.out.println(failure.getTrace());
                failed++;
            }

            @Override
            public void testFinished(Description description) {
                if (!failures.contains(description)) {
                    System.out.println("ok");
                    passed++;
                }
            }

            @Override
            public void testIgnored(Description description) {
                System.out.println("test " + description.getDisplayName() + " ... ignored");
                ignored++;
            }
        });
        String filter = System.getProperty("sprocket.test.filter", "");
        for (String name : args) {
            Class<?> clazz = Class.forName(name);
            if (!filter.isEmpty() && !name.contains(filter)) {
                boolean methodMatches = false;
                for (java.lang.reflect.Method method : clazz.getMethods()) {
                    if (method.getName().contains(filter)) {
                        methodMatches = true;
                        break;
                    }
                }
                if (!methodMatches) {
                    continue;
                }
            }
            Request request = Request.aClass(clazz);
            if (!filter.isEmpty()) {
                request = request.filterWith(new org.junit.runner.manipulation.Filter() {
                    @Override
                    public boolean shouldRun(Description description) {
                        if (description.isTest()) {
                            String display = description.getDisplayName();
                            return display != null && display.contains(filter);
                        }
                        for (Description child : description.getChildren()) {
                            if (shouldRun(child)) {
                                return true;
                            }
                        }
                        return false;
                    }

                    @Override
                    public String describe() {
                        return "Sprocket test filter";
                    }
                });
            }
            Result result = core.run(request);
            if (!result.wasSuccessful()) {
                // failure listener already counted failures
            }
        }
        double seconds = (System.nanoTime() - start) / 1_000_000_000.0;
        System.out.println();
        System.out.println("test result: " + (failed == 0 ? "ok" : "FAILED") + ". "
            + passed + " passed; " + failed + " failed; " + ignored + " ignored; 0 measured; 0 filtered out; finished in "
            + String.format(Locale.ROOT, "%.2fs", seconds));
        if (failed > 0) {
            System.exit(1);
        }
    }
}
"#;
