use super::*;

// Keep the offending element, not just a formatted disk index. Both the writer
// and inspector take exactly the same validation path.
#[derive(Debug)]
pub(super) struct Fault {
    pub target: Target,
    pub detail: String,
}

impl From<Fault> for String {
    fn from(f: Fault) -> String {
        format!("{}: {}", f.target.label(&[]), f.detail)
    }
}

fn fault(target: Target, detail: &str) -> Fault {
    Fault {
        target,
        detail: detail.into(),
    }
}

fn texture(name: &str, target: Target) -> Result<(), Fault> {
    if name.contains([':', '#', '\\', '\0'])
        || name.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(fault(
            target,
            "Expected a relative texture path under assets/",
        ));
    }
    Ok(())
}

fn polygon(vertices: &[Vec2], lines: &[SaveLine], owner: Target) -> Result<(), Fault> {
    if lines.len() < 3 {
        return Err(fault(owner, "incomplete polygon"));
    }
    for (i, w) in lines.iter().enumerate() {
        let target = match owner {
            Target::Sector(index) => Target::Wall(index, i),
            _ => owner,
        };
        if w.start_idx >= vertices.len()
            || w.end_idx >= vertices.len()
            || vertices[w.start_idx] == vertices[w.end_idx]
            || w.end_idx != lines[(i + 1) % lines.len()].start_idx
        {
            return Err(fault(
                target,
                &format!("edge {i}: invalid vertex or open polygon"),
            ));
        }
        for side in std::iter::once(&w.front).chain(&w.back) {
            for path in [&side.upper, &side.middle, &side.lower]
                .into_iter()
                .flatten()
            {
                texture(path, target)?;
            }
        }
    }
    Ok(())
}

impl SaveMap {
    // The editor keeps stable IDs across deletions. Jade indexes the sector array directly.
    pub(super) fn compact_ids(&mut self) -> Result<(), Fault> {
        let mut indices = std::collections::HashMap::new();
        for (i, s) in self.sectors.iter().enumerate() {
            if indices.insert(s.id, i).is_some() {
                return Err(fault(
                    Target::Sector(i),
                    &format!("Duplicate sector ID {}", s.id),
                ));
            }
        }
        for (i, s) in self.sectors.iter_mut().enumerate() {
            s.id = i;
            let remap = |w: &mut SaveLine, target| {
                w.front.facing = i;
                if let Some(b) = &mut w.back {
                    b.facing = *indices
                        .get(&b.facing)
                        .ok_or_else(|| fault(target, "unknown portal target"))?;
                }
                Ok::<_, Fault>(())
            };
            for (edge, w) in s.walls.iter_mut().enumerate() {
                remap(w, Target::Wall(i, edge))?;
            }
            for o in &mut s.obstacles {
                for edge in &mut o.edges {
                    remap(edge, Target::Obstacle(i, o.id))?;
                }
            }
        }
        Ok(())
    }
    // Structural checks apply to drafts too. Spawn and player clearance are runtime constraints.
    pub(super) fn validate(&self) -> Result<(), Fault> {
        if let Some(v) = self.vertices.iter().position(|v| !v.is_finite()) {
            return Err(fault(Target::Vertex(v), "Invalid coordinate"));
        }
        for (i, s) in self.sectors.iter().enumerate() {
            if s.id != i
                || !s.floor_height.is_finite()
                || !s.ceiling_height.is_finite()
                || s.ceiling_height <= s.floor_height
            {
                return Err(fault(Target::Sector(i), "invalid ID or heights"));
            }
            texture(&s.floor_texture, Target::Sector(i))?;
            texture(&s.ceiling_texture, Target::Sector(i))?;
            polygon(&self.vertices, &s.walls, Target::Sector(i))?;
            for (edge, w) in s.walls.iter().enumerate() {
                if let Some(b) = &w.back
                    && (b.facing == i
                        || !self.sectors.get(b.facing).is_some_and(|other| {
                            other.walls.iter().any(|r| {
                                r.start_idx == w.end_idx
                                    && r.end_idx == w.start_idx
                                    && r.back.as_ref().is_some_and(|a| a.facing == i)
                            })
                        }))
                {
                    return Err(fault(Target::Wall(i, edge), "missing return portal"));
                }
            }
            let mut ids = std::collections::HashSet::new();
            for o in &s.obstacles {
                let target = Target::Obstacle(i, o.id);
                if !ids.insert(o.id)
                    || o.id == usize::MAX
                    || !o.top.is_finite()
                    || !o.bottom.is_finite()
                    || o.top <= o.bottom
                    || o.edges.iter().any(|e| e.back.is_some())
                {
                    return Err(fault(target, "invalid obstacle"));
                }
                polygon(&self.vertices, &o.edges, target)?;
                for path in [&o.side_texture, &o.top_texture, &o.bottom_texture] {
                    texture(path, target)?;
                }
            }
        }
        Ok(())
    }
}

pub(crate) const SPAWN: Vec2 = Vec2::splat(50.0);
