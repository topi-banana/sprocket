pub(super) const JUNIT5_RUNNER_SOURCE: &str = r#"
import java.util.Locale;
import org.junit.platform.engine.DiscoverySelector;
import org.junit.platform.launcher.Launcher;
import org.junit.platform.launcher.LauncherDiscoveryRequest;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;
import org.junit.platform.launcher.listeners.SummaryGeneratingListener;
import org.junit.platform.launcher.listeners.TestExecutionSummary;

public class SprocketJUnit5Runner {
    public static void main(String[] args) throws Exception {
        String filter = System.getProperty("sprocket.test.filter", "");
        LauncherDiscoveryRequestBuilder builder = LauncherDiscoveryRequestBuilder.request();
        for (String name : args) {
            Class<?> clazz = Class.forName(name);
            if (filter.isEmpty() || name.contains(filter)) {
                builder.selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectClass(clazz));
                continue;
            }
            for (java.lang.reflect.Method method : clazz.getDeclaredMethods()) {
                if (!method.getName().contains(filter)) {
                    continue;
                }
                boolean isTest = false;
                for (java.lang.annotation.Annotation annotation : method.getAnnotations()) {
                    if (annotation.annotationType().getSimpleName().contains("Test")) {
                        isTest = true;
                        break;
                    }
                }
                if (isTest) {
                    builder.selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectMethod(clazz, method.getName()));
                }
            }
        }
        LauncherDiscoveryRequest request = builder.build();
        Launcher launcher = LauncherFactory.create();
        SummaryGeneratingListener listener = new SummaryGeneratingListener();
        launcher.registerTestExecutionListeners(listener);
        launcher.execute(request);
        TestExecutionSummary summary = listener.getSummary();
        long failed = summary.getTestsFailedCount();
        for (TestExecutionSummary.Failure failure : summary.getFailures()) {
            System.out.println("test " + failure.getTestIdentifier().getDisplayName() + " ... FAILED");
            System.out.println(failure.getException());
        }
        long elapsedMs = summary.getTimeFinished() - summary.getTimeStarted();
        System.out.println();
        System.out.println("test result: " + (failed == 0 ? "ok" : "FAILED") + ". "
            + summary.getTestsSucceededCount() + " passed; " + failed + " failed; "
            + summary.getTestsSkippedCount() + " ignored; 0 measured; 0 filtered out; finished in "
            + String.format(Locale.ROOT, "%.2fs", elapsedMs / 1000.0));
        if (failed > 0) {
            System.exit(1);
        }
    }
}
"#;
