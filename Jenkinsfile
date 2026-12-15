// The release of zigbee2mqtt-rs: ci/release.sh publishes the crates and pushes the tag
// `zigbee2mqtt-rs-{version}` of the main package; this pipeline builds that tag (the other
// crates' tags, like `zigbee2mqtt-rs-ezsp-{version}`, don't match).
//
// On the Rust agent (`docker-rust`):
//   1. the static binaries, cross-compiled for amd64 and arm64 (ci/cross-build.sh)
//   2. the data of the documentation site (ci/docs-data.sh, run with the binaries of 1.),
//      stashed for the node agent
//   3. the GitHub release with its notes and the binaries (ci/jenkins/github-release.sh)
//   4. the multi-arch Docker image (ci/build_all.sh: `<version>`, `latest`, `<hash>`)
// On the node agent (`docker-node`):
//   5. the documentation site (ci/jenkins/docs-build.sh)
//   6. the site on GitHub Pages (ci/jenkins/docs-publish.sh, the gh-pages branch)
//
// Branches only build the binaries; the site is built only to be published. Run on a multibranch
// pipeline with tag discovery; tags are built automatically only with a build strategy for tags
// (basic-branch-build-strategies plugin), otherwise start the tag's job by hand.
//
// docker-rust needs cross with docker, jq, curl and `docker login` to the registries of
// ci/lib.sh; docker-node needs node with npm and git. Credentials: `Jenkins-iot`
// (username and password, the password a GitHub token allowed to write the repository's
// contents; shared with IOT-Platform's pipeline).

pipeline {
    agent none

    options {
        // one release at a time: gh-pages and the image tags are shared
        disableConcurrentBuilds()
        timeout(time: 2, unit: 'HOURS')
    }

    stages {
        stage('Rust') {
            agent { label 'docker-rust' }
            stages {
                stage('Build binaries') {
                    steps {
                        sh 'ci/cross-build.sh'
                    }
                }
                stage('Docs data') {
                    when { tag pattern: 'zigbee2mqtt-rs-\\d.*', comparator: 'REGEXP' }
                    steps {
                        // with the release binaries of 'Build binaries', no debug build
                        sh 'ci/docs-data.sh --prebuilt'
                        stash name: 'docs-data',
                            includes: 'docs/devices/devices.json,docs/reference/settings.json,docs/guide/help.txt'
                    }
                }
                stage('GitHub release') {
                    when { tag pattern: 'zigbee2mqtt-rs-\\d.*', comparator: 'REGEXP' }
                    steps {
                        withCredentials([usernamePassword(credentialsId: 'Jenkins-iot', usernameVariable: 'GITHUB_USER', passwordVariable: 'GITHUB_TOKEN')]) {
                            sh 'ci/jenkins/github-release.sh'
                        }
                    }
                }
                stage('Docker image') {
                    when { tag pattern: 'zigbee2mqtt-rs-\\d.*', comparator: 'REGEXP' }
                    steps {
                        // the binaries of 'Build binaries': cross finds them built
                        sh 'ci/build_all.sh'
                    }
                }
            }
        }
        stage('Docs') {
            // not even the agent for a build that publishes nothing
            when {
                beforeAgent true
                tag pattern: 'zigbee2mqtt-rs-\\d.*', comparator: 'REGEXP'
            }
            agent { label 'docker-node' }
            stages {
                stage('Build docs') {
                    steps {
                        unstash 'docs-data'
                        sh 'ci/jenkins/docs-build.sh'
                    }
                }
                stage('Publish docs') {
                    steps {
                        withCredentials([usernamePassword(credentialsId: 'Jenkins-iot', usernameVariable: 'GITHUB_USER', passwordVariable: 'GITHUB_TOKEN')]) {
                            sh 'ci/jenkins/docs-publish.sh'
                        }
                    }
                }
            }
        }
    }
}
