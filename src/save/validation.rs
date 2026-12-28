use super::*;

fn texture(name: &str) -> Result<(), String> {
    if name.contains([':', '#', '\\', '\0'])
        || name.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err("Expected a relative texture path under assets/".into());
    }
    Ok(())
}

fn polygon(vertices: &[Vec2], lines: &[SaveLine], owner: usize) -> Result<(), String> {
    if lines.len() < 3 {
        return Err(format!("Sector {owner}: incomplete polygon"));
    }
    for (i, w) in lines.iter().enumerate() {
        if w.start_idx >= vertices.len()
            || w.end_idx >= vertices.len()
            || vertices[w.start_idx] == vertices[w.end_idx]
            || w.end_idx != lines[(i + 1) % lines.len()].start_idx
        {
            return Err(format!(
                "Sector {owner}, edge {i}: invalid vertex or open polygon"
            ));
        }
        for side in std::iter::once(&w.front).chain(&w.back) {
            for path in [&side.upper, &side.middle, &side.lower]
                .into_iter()
                .flatten()
            {
                texture(path)?;
            }
        }
    }
    Ok(())
}

impl SaveMap {
    // The editor keeps stable IDs across deletions. Jade indexes the sector array directly.
    pub(super) fn compact_ids(&mut self) -> Result<(), String> {
        let mut indices = std::collections::HashMap::new();
        for (i, s) in self.sectors.iter().enumerate() {
            if indices.insert(s.id, i).is_some() {
                return Err(format!("Duplicate sector ID {}", s.id));
            }
        }
        for (i, s) in self.sectors.iter_mut().enumerate() {
            s.id = i;
            for w in s
                .walls
                .iter_mut()
                .chain(s.obstacles.iter_mut().flat_map(|o| &mut o.edges))
            {
                w.front.facing = i;
                if let Some(b) = &mut w.back {
                    b.facing = *indices
                        .get(&b.facing)
                        .ok_or_else(|| format!("Sector {i}: unknown portal target"))?;
                }
            }
        }
        Ok(())
    }
    // Structural checks apply to drafts too. Spawn and player clearance are runtime constraints.
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.vertices.iter().any(|v| !v.is_finite()) {
            return Err("Invalid coordinate".into());
        }
        for (i, s) in self.sectors.iter().enumerate() {
            if s.id != i
                || !s.floor_height.is_finite()
                || !s.ceiling_height.is_finite()
                || s.ceiling_height <= s.floor_height
            {
                return Err(format!("Sector {i}: invalid ID or heights"));
            }
            texture(&s.floor_texture)?;
            texture(&s.ceiling_texture)?;
            polygon(&self.vertices, &s.walls, i)?;
            for w in &s.walls {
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
                    return Err(format!("Sector {i}: missing return portal"));
                }
            }
            let mut ids = std::collections::HashSet::new();
            for o in &s.obstacles {
                if !ids.insert(o.id)
                    || o.id == usize::MAX
                    || !o.top.is_finite()
                    || !o.bottom.is_finite()
                    || o.top <= o.bottom
                    || o.edges.iter().any(|e| e.back.is_some())
                {
                    return Err(format!("Sector {i}: invalid obstacle"));
                }
                polygon(&self.vertices, &o.edges, i)?;
                for path in [&o.side_texture, &o.top_texture, &o.bottom_texture] {
                    texture(path)?;
                }
            }
        }
        Ok(())
    }
}
