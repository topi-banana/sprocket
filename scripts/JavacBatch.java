import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.OutputStreamWriter;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Locale;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

/**
 * Compiles a manifest of Java source files with the JDK's javac in-process.
 *
 * The manifest is a TSV file with three columns: index, source path, output
 * directory. Each source is compiled in isolation with `-proc:none -d OUT`.
 * Results are printed as `OK<TAB>index` or `FAIL<TAB>index`.
 */
public final class JavacBatch {
    private JavacBatch() {}

    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            System.err.println("usage: JavacBatch MANIFEST.tsv");
            System.exit(2);
        }
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        if (compiler == null) {
            System.err.println("no system Java compiler available; run with a JDK");
            System.exit(1);
        }
        try (BufferedReader input = Files.newBufferedReader(Path.of(args[0]), StandardCharsets.UTF_8);
             PrintWriter output = new PrintWriter(new BufferedWriter(
                     new OutputStreamWriter(System.out, StandardCharsets.UTF_8)))) {
            String line;
            while ((line = input.readLine()) != null) {
                if (line.isEmpty()) {
                    continue;
                }
                String[] fields = line.split("\t", 3);
                if (fields.length != 3) {
                    throw new IllegalArgumentException("invalid manifest line: " + line);
                }
                String index = fields[0];
                Path source = Path.of(fields[1]);
                Path outputDirectory = Path.of(fields[2]);
                boolean ok;
                try {
                    Files.createDirectories(outputDirectory);
                    DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
                    try (StandardJavaFileManager manager = compiler.getStandardFileManager(
                            diagnostics, Locale.ROOT, StandardCharsets.UTF_8)) {
                        Iterable<? extends JavaFileObject> units = manager.getJavaFileObjects(source);
                        List<String> options = List.of("-proc:none", "-d", outputDirectory.toString());
                        ok = Boolean.TRUE.equals(compiler.getTask(
                                null, manager, diagnostics, options, null, units).call());
                    }
                } catch (Throwable failure) {
                    ok = false;
                }
                output.println((ok ? "OK" : "FAIL") + "\t" + index);
            }
        }
    }
}
