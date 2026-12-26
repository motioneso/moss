use crate::{
    manifest::{Capability, Manifest, ABI},
    trust::{self, TrustedRegistry},
};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Utc};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    net::{IpAddr, ToSocketAddrs},
    path::PathBuf,
    time::Duration,
};
use url::Url;

pub const MAX_INDEX: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Artifact {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<crate::catalog_presentation::Presentation>,
    pub id: String,
    pub version: Version,
    pub digest: String,
    pub size: u64,
    pub publisher_key: String,
    pub signature: String,
    pub requires_moss: VersionReq,
    pub abi: String,
    pub capabilities: Vec<Capability>,
    pub migrations: Vec<String>,
    #[serde(default)]
    pub requires: BTreeMap<String, VersionReq>,
    pub changelog: String,
    pub channel: Channel,
    #[serde(default)]
    pub urgent: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    Stable,
    Preview,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Index {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub publish_reviews: BTreeMap<String, crate::registry_review::PublishReview>,
    pub serial: u64,
    pub expires: DateTime<Utc>,
    pub signing_key: String,
    pub modules: Vec<Artifact>,
    #[serde(default)]
    pub revoked: Vec<Revocation>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Revocation {
    pub target: String,
    pub reason: String,
    pub level: RevocationLevel,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RevocationLevel {
    Warn,
    Block,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeenRegistry {
    #[serde(default)]
    pub root_fingerprint: Option<String>,
    pub serial: u64,
    pub index_digest: String,
    pub revocations: BTreeMap<String, Revocation>,
    pub versions: BTreeMap<String, String>,
    /// Resolve publisher aliases to the key revoked at observation time. A root-approved
    /// replacement using the alias does not inherit the compromised key's revocation.
    #[serde(default)]
    pub revoked_publisher_keys: BTreeMap<String, String>,
    #[serde(default)]
    pub publishers: BTreeMap<String, String>,
    #[serde(default)]
    pub configuration: Option<crate::registry_manager::RegistryConfiguration>,
    #[serde(default)]
    pub removed: bool,
}
impl SeenRegistry {
    pub fn accept(&mut self, index: &Index, bytes: &[u8], trust: &TrustedRegistry) -> Result<()> {
        ensure!(
            self.root_fingerprint
                .as_ref()
                .is_none_or(|root| root == &trust.identity.root_fingerprint),
            "The registry root differs from the one already trusted"
        );
        ensure!(
            index.serial >= self.serial,
            "The registry index is older than one already seen"
        );
        let digest = trust::digest(bytes);
        ensure!(
            index.serial != self.serial
                || self.index_digest.is_empty()
                || self.index_digest == digest,
            "The registry reused an index serial"
        );
        let mut next = self.clone();
        next.root_fingerprint = Some(trust.identity.root_fingerprint.clone());
        next.publishers = trust
            .identity
            .publishers
            .values()
            .map(|p| (p.prefix.clone(), p.key.clone()))
            .collect();
        for artifact in &index.modules {
            let version = format!("{}@{}", artifact.id, artifact.version);
            ensure!(
                next.versions
                    .get(&version)
                    .is_none_or(|old| old == &artifact.digest),
                "The registry changed a published version"
            );
            next.versions.insert(version, artifact.digest.clone());
        }
        for rev in &index.revoked {
            // A signing key cannot downgrade a block to a warning.
            if next
                .revocations
                .get(&rev.target)
                .is_some_and(|r| r.level == RevocationLevel::Block)
            {
                continue;
            }
            next.revocations.insert(rev.target.clone(), rev.clone());
        }
        for revocation in next.revocations.values() {
            if let Some(publisher) = trust.identity.publishers.get(&revocation.target) {
                next.revoked_publisher_keys
                    .entry(revocation.target.clone())
                    .or_insert_with(|| {
                        let key = if self.revocations.contains_key(&revocation.target) {
                            self.publishers
                                .get(&publisher.prefix)
                                .unwrap_or(&publisher.key)
                        } else {
                            &publisher.key
                        };
                        key.clone()
                    });
            }
        }
        for target in &trust.identity.lifted_revocations {
            next.revocations.remove(target);
            next.revoked_publisher_keys.remove(target);
        }
        next.serial = index.serial;
        next.index_digest = digest;
        *self = next;
        Ok(())
    }
    pub(crate) fn targets_package(
        &self,
        target: &str,
        digest: &str,
        publisher_id: &str,
        public_key: &str,
    ) -> bool {
        target == digest
            || target == public_key
            || self
                .revoked_publisher_keys
                .get(target)
                .map_or(target == publisher_id, |key| key == public_key)
    }
    /// Shared block policy for installers, runtime dispatch and publisher validation.
    pub fn blocks_package(&self, digest: &str, publisher_id: &str, public_key: &str) -> bool {
        self.revocations.values().any(|revocation| {
            revocation.level == RevocationLevel::Block
                && self.targets_package(&revocation.target, digest, publisher_id, public_key)
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "configuration",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub enum Source {
    Folder(PathBuf),
    Https {
        base: Url,
        allow_private: bool,
        /// An explicit public CA for this source only. Never changes system trust.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        certificate_pem: Option<String>,
    },
}
impl Source {
    pub fn fetch(&self, path: &str, cap: u64) -> Result<Vec<u8>> {
        ensure!(
            crate::manifest::relative_path(path),
            "Unsafe registry file name"
        );
        let mut bytes = Vec::new();
        match self {
            Self::Folder(folder) => {
                let root = vault::Root::open(folder)?;
                let candidate = root.path().join(path);
                let parent = candidate
                    .parent()
                    .context("The registry path has no parent")?;
                let confined = root.subdir(
                    parent
                        .strip_prefix(root.path())?
                        .to_str()
                        .context("Invalid registry path")?
                        .trim_end_matches('/'),
                );
                if parent != root.path() {
                    confined?;
                }
                let meta = std::fs::symlink_metadata(&candidate)?;
                ensure!(
                    meta.is_file() && !meta.file_type().is_symlink(),
                    "Registry entries must be regular files"
                );
                std::fs::File::open(candidate)?
                    .take(cap + 1)
                    .read_to_end(&mut bytes)?;
            }
            Self::Https {
                base,
                allow_private,
                certificate_pem,
            } => {
                ensure!(
                    base.scheme() == "https"
                        && base.username().is_empty()
                        && base.password().is_none()
                        && base.query().is_none()
                        && base.fragment().is_none()
                        && base.path().ends_with('/'),
                    "Registry addresses must be HTTPS folder URLs"
                );
                let url = base.join(path)?;
                let response = https_request_with_ca(
                    &url,
                    *allow_private,
                    Duration::from_secs(30),
                    certificate_pem.as_deref(),
                )?;
                response.take(cap + 1).read_to_end(&mut bytes)?;
            }
        }
        ensure!(
            bytes.len() as u64 <= cap,
            "The registry file exceeds its size limit"
        );
        Ok(bytes)
    }
}
/// Resolve once, validate every address, and pin that resolution for the request. Redirects and
/// ambient proxy settings are disabled so neither can bypass the destination check.
pub fn https_request(
    url: &Url,
    allow_private: bool,
    timeout: Duration,
) -> Result<reqwest::blocking::Response> {
    https_request_with_ca(url, allow_private, timeout, None)
}
fn https_request_with_ca(
    url: &Url,
    allow_private: bool,
    timeout: Duration,
    certificate_pem: Option<&str>,
) -> Result<reqwest::blocking::Response> {
    ensure!(
        url.scheme() == "https" && url.username().is_empty() && url.password().is_none(),
        "Only HTTPS destinations are allowed"
    );
    let host = url.host_str().context("The URL needs a host")?;
    let addresses: Vec<_> = (host, url.port_or_known_default().unwrap_or(443))
        .to_socket_addrs()?
        .collect();
    ensure!(
        !addresses.is_empty() && (allow_private || addresses.iter().all(|a| public_ip(a.ip()))),
        "This destination resolves to a private or reserved network"
    );
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(pem) = certificate_pem {
        ensure!(pem.len() <= 64 * 1024, "Registry CA is too large");
        builder = builder.add_root_certificate(reqwest::Certificate::from_pem(pem.as_bytes())?);
    }
    let client = builder
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .resolve_to_addrs(host, &addresses)
        .build()?;
    let response = client.get(url.clone()).send()?;
    ensure!(
        response.status().is_success(),
        "The service did not return a successful response"
    );
    Ok(response)
}
pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || a == 169 && b == 254
                || a == 172 && (16..=31).contains(&b)
                || a == 192 && b == 168
                || a == 100 && (64..=127).contains(&b)
                || a == 192 && b == 0
                || a == 192 && b == 2
                || a == 198 && (b == 18 || b == 19 || b == 51 && c == 100)
                || a == 203 && b == 0 && c == 113)
        }
        IpAddr::V6(v) => v
            .to_ipv4_mapped()
            .map(|v| public_ip(v.into()))
            .unwrap_or_else(|| {
                let s = v.segments();
                (s[0] & 0xe000) == 0x2000
                    && !(s[0] == 0x2001 && s[1] <= 0x1ff)
                    && !(s[0] == 0x2001 && s[1] == 0xdb8)
            }),
    }
}
pub struct Catalog {
    pub trust: TrustedRegistry,
    pub index: Index,
    pub source: Source,
    documents: BTreeMap<String, Vec<u8>>,
}
impl Catalog {
    pub fn verify_bundle(&self, bytes: &[u8], signature: &[u8]) -> Result<()> {
        let bundle: crate::bundle::BundleManifest = serde_json::from_slice(bytes)?;
        ensure!(
            bundle.signing_key == self.index.signing_key,
            "Wrong bundle signing key"
        );
        trust::verify(
            &self.trust.identity.index_keys[&bundle.signing_key],
            bytes,
            std::str::from_utf8(signature)?,
        )?;
        ensure!(
            bundle.registry == self.trust.identity.id
                && bundle.index_digest == trust::digest(&self.documents["index.json"])
                && bundle.serial == self.index.serial,
            "Bundle does not match signed index"
        );
        let mut ids = BTreeSet::new();
        for entry in bundle.default.iter().chain(&bundle.optional) {
            ensure!(ids.insert(&entry.id), "Repeated bundle module");
            let artifact = self
                .index
                .modules
                .iter()
                .find(|a| a.id == entry.id && a.version == entry.version)
                .context("Bundle version is missing")?;
            ensure!(
                entry.digest == artifact.digest
                    && entry.publisher_key == artifact.publisher_key
                    && entry.signature == artifact.signature,
                "Bundle package does not match signed index"
            );
        }
        Ok(())
    }
    pub fn assert_current(&self, seen: &SeenRegistry) -> Result<()> {
        ensure!(
            !seen.removed
                && seen.root_fingerprint.as_ref() == Some(&self.trust.identity.root_fingerprint)
                && self.index.serial == seen.serial
                && self
                    .documents
                    .get("index.json")
                    .is_some_and(|bytes| trust::digest(bytes) == seen.index_digest),
            "Refresh the registry before using this stale or untrusted catalog"
        );
        Ok(())
    }
    /// Fetches and verifies the production first-party registry pinned to Moss's real release key and key ID.
    /// On any refusal, `seen` is left unchanged.
    pub fn fetch_release(source: Source, seen: &mut SeenRegistry) -> Result<Self> {
        let mut next = seen.clone();
        let catalog = Self::fetch(
            source,
            trust::RELEASE_REGISTRY_PUBLIC_KEY,
            trust::RELEASE_REGISTRY_PUBLIC_KEY,
            &mut next,
        )?;
        ensure!(
            catalog.trust.identity.id == trust::RELEASE_REGISTRY_ID
                && catalog.index.signing_key == trust::RELEASE_REGISTRY_KEY_ID
                && catalog
                    .trust
                    .identity
                    .index_keys
                    .get(trust::RELEASE_REGISTRY_KEY_ID)
                    .map(String::as_str)
                    == Some(trust::RELEASE_REGISTRY_PUBLIC_KEY),
            "The registry index does not match Moss's release signing key"
        );
        *seen = next;
        Ok(catalog)
    }
    /// The caller commits `seen` durably before using this catalog to install anything.
    pub fn fetch(
        source: Source,
        root_key: &str,
        first_party_key: &str,
        seen: &mut SeenRegistry,
    ) -> Result<Self> {
        let identity = source.fetch("registry.json", 1024 * 1024)?;
        let sig = String::from_utf8(source.fetch("registry.json.sig", 4096)?)?;
        let root_signature = sig.as_bytes().to_vec();
        let trust = TrustedRegistry::open(&identity, &sig, root_key, first_party_key)?;
        let bytes = source.fetch("index.json", MAX_INDEX)?;
        let sig = String::from_utf8(source.fetch("index.json.sig", 4096)?)?;
        let index: Index = serde_json::from_slice(&bytes)?;
        let key = trust
            .identity
            .index_keys
            .get(&index.signing_key)
            .context("The index signing key is not trusted")?;
        trust::verify(key, &bytes, &sig)?;
        let mut versions = BTreeSet::new();
        for artifact in &index.modules {
            if let Some(presentation) = &artifact.presentation {
                presentation.validate()?;
            }
            ensure!(
                crate::manifest::identifier(&artifact.id)
                    && trust::valid_digest(&artifact.digest)
                    && artifact.size <= crate::archive::MAX_PACKAGE
                    && versions.insert((&artifact.id, &artifact.version)),
                "An index package entry is invalid or repeated"
            );
            trust.verify_package(
                &artifact.publisher_key,
                &artifact.id,
                &artifact.digest,
                &artifact.signature,
            )?;
        }
        seen.accept(&index, &bytes, &trust)?;
        let documents = BTreeMap::from([
            ("registry.json".into(), identity),
            ("registry.json.sig".into(), root_signature),
            ("index.json".into(), bytes),
            ("index.json.sig".into(), sig.into_bytes()),
        ]);
        Ok(Self {
            trust,
            index,
            source,
            documents,
        })
    }
    pub fn save_metadata(&self, destination: &std::path::Path) -> Result<()> {
        let root = vault::Root::create(destination)?;
        for (name, bytes) in &self.documents {
            root.write(name, bytes)?;
        }
        Ok(())
    }
    /// Copy verified metadata and content-addressed blobs without changing any signature.
    pub fn mirror(&self, destination: &std::path::Path) -> Result<()> {
        let root = vault::Root::create(destination)?;
        let packages = root.create_subdir("packages")?;
        for artifact in &self.index.modules {
            let bytes = self.source.fetch(
                &format!("packages/{}.mosspkg", artifact.digest),
                artifact.size,
            )?;
            ensure!(
                bytes.len() as u64 == artifact.size && trust::digest(&bytes) == artifact.digest,
                "The mirrored package does not match the index"
            );
            packages.write(&format!("{}.mosspkg", artifact.digest), &bytes)?;
            packages.write(
                &format!("{}.mosspkg.sig", artifact.digest),
                artifact.signature.as_bytes(),
            )?;
        }
        // Metadata is published last, after every referenced package exists.
        for (name, bytes) in &self.documents {
            root.write(name, bytes)?;
        }
        Ok(())
    }
    pub fn select(
        &self,
        id: &str,
        pin: Option<&Version>,
        moss: &Version,
        installed: &BTreeMap<String, Version>,
        seen: &SeenRegistry,
    ) -> Result<&Artifact> {
        ensure!(
            self.index.expires > Utc::now(),
            "This registry index has expired; installed modules keep running"
        );
        let artifact = self
            .index
            .modules
            .iter()
            .filter(|a| {
                a.id == id && a.channel == Channel::Stable && pin.is_none_or(|v| v == &a.version)
            })
            .max_by_key(|a| &a.version)
            .context("This module version is not in the registry")?;
        ensure!(
            !seen.blocks_package(
                &artifact.digest,
                &artifact.publisher_key,
                &self
                    .trust
                    .publisher(&artifact.publisher_key, &artifact.id)?
                    .key
            ),
            "This package or its publisher has been blocked"
        );
        ensure!(
            artifact.requires_moss.matches(moss) && artifact.abi == ABI,
            "This module needs a different Moss version"
        );
        for (id, range) in &artifact.requires {
            ensure!(
                installed.get(id).is_some_and(|v| range.matches(v)),
                "A required module is missing or incompatible: {id}"
            );
        }
        Ok(artifact)
    }
    pub fn download(&self, artifact: &Artifact, moss: &Version) -> Result<crate::archive::Package> {
        let path = format!("packages/{}.mosspkg", artifact.digest);
        let bytes = self.source.fetch(&path, artifact.size)?;
        self.read_download(artifact, &bytes, moss)
    }
    /// Authenticate a historical release for publish review, regardless of its host range.
    pub fn download_for_review(&self, artifact: &Artifact) -> Result<crate::archive::Package> {
        let path = format!("packages/{}.mosspkg", artifact.digest);
        let bytes = self.source.fetch(&path, artifact.size)?;
        self.read_download_for_review(artifact, &bytes)
    }
    pub fn read_download(
        &self,
        artifact: &Artifact,
        bytes: &[u8],
        moss: &Version,
    ) -> Result<crate::archive::Package> {
        let package = self
            .read_download_for_review(artifact, bytes)
            .context(crate::install_progress::InstallFailure::Verification)?;
        package.manifest.check_moss_version(moss)?;
        Ok(package)
    }
    fn read_download_for_review(
        &self,
        artifact: &Artifact,
        bytes: &[u8],
    ) -> Result<crate::archive::Package> {
        ensure!(
            bytes.len() as u64 == artifact.size,
            "The package size does not match"
        );
        self.trust.verify_package(
            &artifact.publisher_key,
            &artifact.id,
            &artifact.digest,
            &artifact.signature,
        )?;
        let package = crate::archive::Package::read_for_review(bytes, &artifact.digest)?;
        compare_manifest(&package.manifest, artifact)?;
        Ok(package)
    }
}
pub fn compare_manifest(manifest: &Manifest, artifact: &Artifact) -> Result<()> {
    ensure!(
        manifest.id == artifact.id
            && manifest.version == artifact.version
            && manifest.requires_moss == artifact.requires_moss
            && manifest.abi == artifact.abi
            && manifest.capabilities == artifact.capabilities
            && manifest.database.migrations == artifact.migrations
            && manifest.requires == artifact.requires,
        "The package manifest does not match the signed index"
    );
    Ok(())
}
/// Imported lists add modules and pins only. Absence never means removal.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleList {
    pub modules: Vec<ModulePin>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModulePin {
    pub id: String,
    pub registry: String,
    pub version: Option<Version>,
}
impl ModuleList {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 1024 * 1024, "The module list is too large");
        let list: Self = serde_json::from_slice(bytes)?;
        let mut ids = BTreeSet::new();
        for item in &list.modules {
            ensure!(
                crate::manifest::identifier(&item.id)
                    && crate::manifest::identifier(&item.registry)
                    && ids.insert(&item.id),
                "Invalid or repeated module list entry"
            );
        }
        Ok(list)
    }
}
pub fn same_publisher(catalogs: &[&Catalog], id: &str) -> Result<()> {
    let mut publisher = None;
    for catalog in catalogs {
        for artifact in catalog.index.modules.iter().filter(|a| a.id == id) {
            let key = &catalog.trust.publisher(&artifact.publisher_key, id)?.key;
            if publisher.is_some_and(|old| old != key) {
                bail!("Registries disagree about who publishes this module");
            }
            publisher = Some(key);
        }
    }
    Ok(())
}
