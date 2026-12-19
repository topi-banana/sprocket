pub(crate) fn lookup_alias(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "guava" => Some(("com.google.guava", "guava")),
        "gson" => Some(("com.google.code.gson", "gson")),
        "junit" => Some(("junit", "junit")),
        "junit-jupiter" => Some(("org.junit.jupiter", "junit-jupiter")),
        "junit-jupiter-api" => Some(("org.junit.jupiter", "junit-jupiter-api")),
        "junit-jupiter-engine" => Some(("org.junit.jupiter", "junit-jupiter-engine")),
        "commons-lang3" => Some(("org.apache.commons", "commons-lang3")),
        "commons-io" => Some(("commons-io", "commons-io")),
        "commons-codec" => Some(("commons-codec", "commons-codec")),
        "commons-logging" => Some(("commons-logging", "commons-logging")),
        "commons-compress" => Some(("org.apache.commons", "commons-compress")),
        "commons-collections4" => Some(("org.apache.commons", "commons-collections4")),
        "jackson-databind" => Some(("com.fasterxml.jackson.core", "jackson-databind")),
        "jackson-core" => Some(("com.fasterxml.jackson.core", "jackson-core")),
        "jackson-annotations" => Some(("com.fasterxml.jackson.core", "jackson-annotations")),
        "jackson-datatype-jsr310" => {
            Some(("com.fasterxml.jackson.datatype", "jackson-datatype-jsr310"))
        }
        "slf4j-api" => Some(("org.slf4j", "slf4j-api")),
        "slf4j-simple" => Some(("org.slf4j", "slf4j-simple")),
        "log4j-api" => Some(("org.apache.logging.log4j", "log4j-api")),
        "log4j-core" => Some(("org.apache.logging.log4j", "log4j-core")),
        "spring-boot-starter-web" => Some(("org.springframework.boot", "spring-boot-starter-web")),
        "spring-boot-starter" => Some(("org.springframework.boot", "spring-boot-starter")),
        "spring-boot-dependencies" => {
            Some(("org.springframework.boot", "spring-boot-dependencies"))
        }
        "spring-core" => Some(("org.springframework", "spring-core")),
        "spring-context" => Some(("org.springframework", "spring-context")),
        "spring-webmvc" => Some(("org.springframework", "spring-webmvc")),
        "okhttp" => Some(("com.squareup.okhttp3", "okhttp")),
        "retrofit" => Some(("com.squareup.retrofit2", "retrofit")),
        "lombok" => Some(("org.projectlombok", "lombok")),
        "h2" => Some(("com.h2database", "h2")),
        "postgresql" => Some(("org.postgresql", "postgresql")),
        "mysql-connector-j" => Some(("com.mysql", "mysql-connector-j")),
        "sqlite-jdbc" => Some(("org.xerial", "sqlite-jdbc")),
        "junit-platform-console-standalone" => {
            Some(("org.junit.platform", "junit-platform-console-standalone"))
        }
        _ => None,
    }
}
