//! Constellations: named visual groups of documents.

use uuid::Uuid;

use crate::error::{QuazarError, Result};
use crate::model::Constellation;
use crate::universe::Universe;

impl Universe {
    /// Create a constellation and save `universe.toml`. Returns its id.
    pub fn create_constellation(&mut self, name: &str, color: &str) -> Result<Uuid> {
        let name = name.trim();
        if name.is_empty() {
            return Err(QuazarError::InvalidInput(
                "constellation name must not be empty".to_string(),
            ));
        }
        let color = color.trim();
        let constellation = Constellation {
            id: Uuid::new_v4(),
            name: name.to_string(),
            color: if color.is_empty() {
                "#9ecbff".to_string()
            } else {
                color.to_string()
            },
        };
        let id = constellation.id;
        self.meta.constellations.push(constellation);
        self.save_meta()?;
        Ok(id)
    }

    /// Rename a constellation and save `universe.toml`.
    pub fn rename_constellation(&mut self, id: Uuid, new_name: &str) -> Result<()> {
        let name = new_name.trim();
        if name.is_empty() {
            return Err(QuazarError::InvalidInput(
                "constellation name must not be empty".to_string(),
            ));
        }
        let constellation = self
            .meta
            .constellations
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| QuazarError::NotFound(format!("constellation {id}")))?;
        constellation.name = name.to_string();
        self.save_meta()
    }

    /// Assign a document to a constellation (or unassign with `None`).
    /// Persistent fields are written to disk and the index is updated without
    /// touching `updated_at`.
    pub fn assign_constellation(
        &mut self,
        doc_id: Uuid,
        constellation_id: Option<Uuid>,
    ) -> Result<()> {
        if let Some(cid) = constellation_id {
            if !self.meta.constellations.iter().any(|c| c.id == cid) {
                return Err(QuazarError::NotFound(format!("constellation {cid}")));
            }
        }
        let mut doc = self
            .get(doc_id)
            .cloned()
            .ok_or_else(|| QuazarError::NotFound(format!("document {doc_id}")))?;
        if doc.constellation_id == constellation_id {
            return Ok(());
        }
        doc.constellation_id = constellation_id;
        self.persist_doc_unchanged(doc)
    }

    /// Delete a constellation. Documents assigned to it are unassigned (not
    /// deleted); their files and index rows are updated and `universe.toml`
    /// is saved.
    pub fn delete_constellation(&mut self, id: Uuid) -> Result<()> {
        let pos = self
            .meta
            .constellations
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| QuazarError::NotFound(format!("constellation {id}")))?;
        self.meta.constellations.remove(pos);
        self.save_meta()?;
        let affected: Vec<Uuid> = self
            .docs
            .iter()
            .filter(|d| d.constellation_id == Some(id))
            .map(|d| d.id)
            .collect();
        for doc_id in affected {
            let Some(mut doc) = self.get(doc_id).cloned() else {
                continue;
            };
            doc.constellation_id = None;
            self.persist_doc_unchanged(doc)?;
        }
        Ok(())
    }

    /// Ids of documents currently assigned to a constellation.
    pub fn docs_in_constellation(&self, id: Uuid) -> Vec<Uuid> {
        self.docs
            .iter()
            .filter(|d| d.constellation_id == Some(id))
            .map(|d| d.id)
            .collect()
    }
}
