pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        for ((module, repo) in mapOf("words-client" to "ccez-lang-core", "words-offline" to "ccez-words-android")) {
            exclusiveContent {
                forRepository {
                    ivy {
                        url = uri("https://github.com/chris-straka/$repo/releases/download")
                        patternLayout { artifact("v[revision]/[artifact]-[revision].[ext]") }
                        metadataSources { artifact() }
                    }
                }
                filter { includeModule("uk.ccez", module) }
            }
        }
        google()
        mavenCentral()
    }
}
rootProject.name = "ccez-keys"
include(":app")
