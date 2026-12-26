//! Projection mutations. Canonical notes and user actions are coordinated by the service.
use crate::repository::{
    and, first, identity_response, link_response, orders, response, Repository, CANDIDATES, EVENTS,
    IDENTITIES, LINKS, LINK_SOURCES, PEOPLE,
};
use moss_module_sdk::{
    query::{Compare, Conflict, Filter, Query},
    Error, Host, Result,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IdentityInput {
    pub person_id: Option<String>,
    pub identity_kind: String,
    pub source_kind: String,
    pub normalized_value: String,
    pub display_value: String,
    pub source_ref: Option<String>,
    pub source_ref_hash: Option<String>,
    pub status: Option<String>,
    pub confidence: Option<f64>,
    pub provenance: Option<String>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkInput {
    pub person_id: String,
    pub source_kind: String,
    pub source_ref: String,
    pub source_ref_hash: String,
    pub link_kind: String,
    pub source_label: Option<String>,
    pub summary: Option<String>,
    pub occurred_at: Option<String>,
    pub source_updated_at: Option<String>,
    pub confidence: Option<f64>,
    pub provenance: Option<String>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidateInput {
    pub candidate_kind: String,
    pub primary_person_id: Option<String>,
    pub secondary_person_id: Option<String>,
    pub identity_id: Option<String>,
    pub suggested_display_name: Option<String>,
    pub reason_summary: Option<String>,
    pub confidence: Option<f64>,
    pub ids: Vec<String>,
}

impl<H: Host + ?Sized> Repository<'_, H> {
    pub fn identity(&self, id: &str) -> Result<Value> {
        self.one(IDENTITIES, Filter::eq("id", id))?
            .ok_or_else(|| Error::new("Identity not found"))
    }
    pub fn upsert_identity(&self, input: &IdentityInput) -> Result<Value> {
        if let Some(person) = &input.person_id {
            self.person(person)?;
        }
        let now = self.now()?;
        let status = input.status.as_deref().unwrap_or("active");
        let values = json!({"person_id":input.person_id,"identity_kind":input.identity_kind,"source_kind":input.source_kind,
            "normalized_value":input.normalized_value,"display_value":input.display_value,"source_ref":input.source_ref,
            "source_ref_hash":input.source_ref_hash,"status":status,"confidence":input.confidence.unwrap_or(0.5),
            "provenance":input.provenance.as_deref().unwrap_or("source"),"first_seen_at":now,"last_seen_at":now,"created_at":now,"updated_at":now});
        if status != "active"
            || !matches!(
                input.identity_kind.as_str(),
                "email_address" | "source_identity"
            )
        {
            return Ok(identity_response(self.insert(IDENTITIES, values)?));
        }
        // The legacy index is partial. Conflict-ignore waits on a racing insert;
        // the subsequent owner-scoped update preserves first-seen/confidence/source.
        let mut insert = Query::insert(crate::repository::fields(values)?);
        insert.conflict = Conflict::Ignore;
        let rows = self.query(IDENTITIES, insert)?;
        if let Some(row) = rows.into_iter().next() {
            return Ok(identity_response(row));
        }
        let rows = self.update(IDENTITIES, and(vec![
            Filter::eq("identity_kind", input.identity_kind.clone()), Filter::eq("source_kind", input.source_kind.clone()),
            Filter::eq("normalized_value", input.normalized_value.clone()), Filter::eq("status", "active"),
        ]), json!({"person_id":input.person_id,"display_value":input.display_value,"last_seen_at":now,"updated_at":now}))?;
        Ok(identity_response(first(rows)?))
    }
    pub fn upsert_link(&self, input: &LinkInput) -> Result<Value> {
        self.person(&input.person_id)?;
        let now = self.now()?;
        let initial = json!({"person_id":input.person_id,"source_kind":input.source_kind,"source_ref":input.source_ref,
            "source_ref_hash":input.source_ref_hash,"link_kind":input.link_kind,"source_label":input.source_label,
            "summary":input.summary,"occurred_at":input.occurred_at,"source_updated_at":input.source_updated_at,
            "confidence":input.confidence.unwrap_or(0.5),"provenance":input.provenance.as_deref().unwrap_or("source"),
            "created_at":now,"updated_at":now});
        let update = json!({"source_label":input.source_label,"summary":input.summary,"source_updated_at":input.source_updated_at,"updated_at":now});
        Ok(link_response(self.upsert(
            LINKS,
            &["owner_user_id", "person_id", "source_ref_hash", "link_kind"],
            initial,
            update,
        )?))
    }
    pub fn upsert_link_source(
        &self,
        link: &str,
        identity: Option<&str>,
        hash: &str,
        kind: &str,
        confidence: f64,
    ) -> Result<Value> {
        self.one(LINKS, Filter::eq("id", link))?
            .ok_or_else(|| Error::new("Link not found"))?;
        if let Some(id) = identity {
            self.identity(id)?;
        }
        let row = self.upsert(LINK_SOURCES, &["owner_user_id","link_id","source_ref_hash"],
            json!({"link_id":link,"identity_id":identity,"source_ref_hash":hash,"link_kind":kind,"confidence":confidence,"created_at":self.now()?}),
            json!({"confidence":confidence}))?;
        Ok(response(
            row,
            &[
                ("id", "id"),
                ("owner_user_id", "ownerUserId"),
                ("link_id", "linkId"),
                ("identity_id", "identityId"),
                ("source_ref_hash", "sourceRefHash"),
                ("link_kind", "linkKind"),
                ("confidence", "confidence"),
                ("created_at", "createdAt"),
            ],
        ))
    }
    pub fn upsert_candidate(&self, input: &CandidateInput) -> Result<Value> {
        for id in [&input.primary_person_id, &input.secondary_person_id]
            .into_iter()
            .flatten()
        {
            self.person(id)?;
        }
        if let Some(id) = &input.identity_id {
            self.identity(id)?;
        }
        let now = self.now()?;
        let row = self.upsert(CANDIDATES, &["owner_user_id","candidate_signature"],
            json!({"candidate_kind":input.candidate_kind,"status":"pending","primary_person_id":input.primary_person_id,
                "secondary_person_id":input.secondary_person_id,"identity_id":input.identity_id,"suggested_display_name":input.suggested_display_name,
                "reason_summary":input.reason_summary,"confidence":input.confidence.unwrap_or(0.5),
                "candidate_signature":crate::matching::candidate_signature(&input.candidate_kind,&input.ids),"created_at":now,"updated_at":now}),
            json!({"confidence":input.confidence.unwrap_or(0.5),"updated_at":now}))?;
        Ok(candidate_response(row))
    }
    pub fn candidate(&self, id: &str) -> Result<Value> {
        self.one(CANDIDATES, Filter::eq("id", id))?
            .map(candidate_response)
            .ok_or_else(|| Error::new("Candidate not found"))
    }
    pub fn candidates(&self, status: Option<&str>) -> Result<Vec<Value>> {
        Ok(self
            .select(
                CANDIDATES,
                Filter::eq(
                    "status",
                    status.filter(|s| !s.is_empty()).unwrap_or("pending"),
                ),
                orders(&[("created_at", true), ("id", false)]),
                None,
            )?
            .into_iter()
            .map(candidate_response)
            .collect())
    }
    /// Records a decision and reports whether it is new. The same decision again changes
    /// nothing. An accepted suggestion is final, because accepting already changed the people.
    pub fn decide_candidate(&self, id: &str, status: &str) -> Result<bool> {
        let not = |status: &str| Filter::Compare {
            column: "status".into(),
            op: Compare::Ne,
            value: json!(status),
        };
        let decided = self.update(
            CANDIDATES,
            and(vec![Filter::eq("id", id), not("accepted"), not(status)]),
            json!({"status":status,"updated_at":self.now()?}),
        )?;
        if !decided.is_empty() {
            return Ok(true);
        }
        if self.candidate(id)?["status"] == status {
            return Ok(false);
        }
        Err(Error::public(
            "person_match_already_accepted",
            "This match was already accepted.",
        ))
    }
    pub fn event(
        &self,
        kind: &str,
        person: Option<&str>,
        secondary: Option<&str>,
        identity: Option<&str>,
        candidate: Option<&str>,
        hash: Option<&str>,
    ) -> Result<Value> {
        for id in [person, secondary].into_iter().flatten() {
            self.person(id)?;
        }
        if let Some(id) = identity {
            self.identity(id)?;
        }
        if let Some(id) = candidate {
            self.candidate(id)?;
        }
        let row = self.insert(EVENTS,json!({"event_kind":kind,"person_id":person,"secondary_person_id":secondary,
            "identity_id":identity,"candidate_id":candidate,"source_ref_hash":hash,"created_at":self.now()?}))?;
        Ok(response(
            row,
            &[
                ("id", "id"),
                ("owner_user_id", "ownerUserId"),
                ("event_kind", "eventKind"),
                ("person_id", "personId"),
                ("secondary_person_id", "secondaryPersonId"),
                ("identity_id", "identityId"),
                ("candidate_id", "candidateId"),
                ("source_ref_hash", "sourceRefHash"),
                ("created_at", "createdAt"),
            ],
        ))
    }
    pub fn merge(&self, primary: &str, secondary: &str) -> Result<Value> {
        // The stored IDs compare equal even when the caller spells one UUID two ways.
        let primary = &person_id(&self.person(primary)?)?;
        let secondary = &person_id(&self.person(secondary)?)?;
        if primary == secondary {
            return Err(Error::public(
                "person_merge_same",
                "A person cannot be merged into themselves.",
            ));
        }
        self.hold_unmerged(primary.min(secondary))?;
        self.hold_unmerged(primary.max(secondary))?;
        let now = self.now()?;
        self.update(
            IDENTITIES,
            Filter::eq("person_id", secondary.as_str()),
            json!({"person_id":primary,"updated_at":now}),
        )?;
        self.move_links(primary, secondary, &now)?;
        // People merged into the secondary earlier follow it, so they still point at a live person.
        self.update(
            PEOPLE,
            and(vec![
                Filter::eq("merged_into_person_id", secondary.as_str()),
                Filter::eq("status", "merged"),
            ]),
            json!({"merged_into_person_id":primary,"updated_at":now}),
        )?;
        self.update(PEOPLE,Filter::eq("id",secondary.as_str()),json!({"status":"merged","merged_into_person_id":primary,"merged_at":now,"updated_at":now}))?;
        self.event("merged", Some(primary), Some(secondary), None, None, None)?;
        self.person(primary)
    }
    /// Refuses a merged person. The write changes no value. It locks the row until the call
    /// ends, so of two opposite merges the later one sees the earlier one and is refused.
    fn hold_unmerged(&self, id: &str) -> Result<()> {
        let unmerged = and(vec![
            Filter::eq("id", id),
            Filter::Compare {
                column: "status".into(),
                op: Compare::Ne,
                value: json!("merged"),
            },
        ]);
        if self.update(PEOPLE, unmerged, json!({"id":id}))?.is_empty() {
            return Err(Error::public(
                "person_already_merged",
                "One of these people was already merged into someone else.",
            ));
        }
        Ok(())
    }
    /// Moves each link the primary does not have. A link to a source both people share stays on
    /// the merged person, because the primary may hold only one link per source and link kind.
    fn move_links(&self, primary: &str, secondary: &str, now: &str) -> Result<()> {
        let key = |link: &Value| (link["source_ref_hash"].clone(), link["link_kind"].clone());
        let links = self.select(
            LINKS,
            Filter::eq("person_id", secondary),
            orders(&[("id", false)]),
            None,
        )?;
        // One membership filter takes at most a thousand values.
        for links in links.chunks(1000) {
            let shared: Vec<_> = self
                .select(
                    LINKS,
                    and(vec![
                        Filter::eq("person_id", primary),
                        Filter::In {
                            column: "source_ref_hash".into(),
                            values: links.iter().map(|l| l["source_ref_hash"].clone()).collect(),
                        },
                    ]),
                    orders(&[("id", false)]),
                    None,
                )?
                .iter()
                .map(key)
                .collect();
            let moving = links.iter().filter(|link| !shared.contains(&key(link)));
            self.update(
                LINKS,
                Filter::In {
                    column: "id".into(),
                    values: moving.map(|link| link["id"].clone()).collect(),
                },
                json!({"person_id":primary,"updated_at":now}),
            )?;
        }
        Ok(())
    }
    pub fn split_identity(
        &self,
        identity: &str,
        target: Option<&str>,
        name: Option<&str>,
    ) -> Result<Value> {
        let row = self.identity(identity)?;
        let person = if let Some(id) = target.filter(|s| !s.is_empty()) {
            self.person(id)?
        } else {
            self.find_or_create_person(name.unwrap_or(row["display_value"].as_str().unwrap_or("")))?
        };
        let to = person["id"]
            .as_str()
            .ok_or_else(|| Error::new("Invalid person"))?;
        self.update(
            IDENTITIES,
            Filter::eq("id", identity),
            json!({"person_id":to,"updated_at":self.now()?}),
        )?;
        if let Some(from) = row["person_id"].as_str() {
            self.event("split", Some(from), Some(to), Some(identity), None, None)?;
        }
        self.event(
            "identity_linked",
            Some(to),
            None,
            Some(identity),
            None,
            None,
        )?;
        self.person(to)
    }
}

fn person_id(person: &Value) -> Result<String> {
    person["id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::new("Invalid person"))
}

fn candidate_response(row: Value) -> Value {
    response(
        row,
        &[
            ("id", "id"),
            ("owner_user_id", "ownerUserId"),
            ("candidate_kind", "candidateKind"),
            ("status", "status"),
            ("primary_person_id", "primaryPersonId"),
            ("secondary_person_id", "secondaryPersonId"),
            ("identity_id", "identityId"),
            ("suggested_display_name", "suggestedDisplayName"),
            ("reason_summary", "reasonSummary"),
            ("confidence", "confidence"),
            ("candidate_signature", "candidateSignature"),
            ("created_at", "createdAt"),
            ("updated_at", "updatedAt"),
        ],
    )
}
