use yu_log::Boundary;

use crate::code;
use crate::diag;
use crate::tables::VarImage;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SysVarDecl {
    pub name: String,
   
    pub value_type: u8,
    pub dims: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SysVarSource {
   
    Ycd { path: String, sha256: String },
   
    AbiProfile { name: &'static str, sha256: String },
}

impl SysVarSource {
    pub fn describe(&self) -> String {
        match self {
            SysVarSource::Ycd { path, sha256 } => {
                format!("project YSCom.ycd ({path}, sha256 {sha256})")
            }
            SysVarSource::AbiProfile { name, sha256 } => {
                format!("engine ABI profile {name} (ycd sha256 {sha256})")
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct SysVarTable {
    pub decls: Vec<SysVarDecl>,
    pub source: SysVarSource,
   
    pub covers: String,
   
   
    pub source_ysv_sha256: Option<String>,
   
    pub derivation: Option<String>,
}

const ABI_TSV_0255: &str = include_str!("../data/sysvar-abi-0255-81a05c0c.tsv");
const ABI_TSV_0292: &str = include_str!("../data/sysvar-abi-0292-e7016b1e.tsv");
const ABI_TSV_0450: &str = include_str!("../data/sysvar-abi-0450-ad2025bf.tsv");
const ABI_TSV_0451: &str = include_str!("../data/sysvar-abi-0451-2caf6952.tsv");
const ABI_TSV_0452: &str = include_str!("../data/sysvar-abi-0452-02bb60dc.tsv");
const ABI_TSV_0453: &str = include_str!("../data/sysvar-abi-0453-0454-5e57c9ca.tsv");
const ABI_TSV_0455: &str = include_str!("../data/sysvar-abi-0455-0459-1ef473cf.tsv");
const ABI_TSV_0460: &str = include_str!("../data/sysvar-abi-0460-0461-f6f00119.tsv");
const ABI_TSV_0462: &str = include_str!("../data/sysvar-abi-0462-e96801fb.tsv");
const ABI_TSV_0463: &str = include_str!("../data/sysvar-abi-0463-13789d04.tsv");
const ABI_TSV_0464: &str = include_str!("../data/sysvar-abi-0464-190ac8df.tsv");
const ABI_TSV_0465: &str = include_str!("../data/sysvar-abi-0465-fbaf84e2.tsv");
const ABI_TSV_0466: &str = include_str!("../data/sysvar-abi-0466-79b8669d.tsv");
const ABI_TSV_0470: &str = include_str!("../data/sysvar-abi-0470-aab15df0.tsv");
const ABI_TSV_0471: &str = include_str!("../data/sysvar-abi-0471-91a558a9.tsv");
const ABI_TSV_0472: &str = include_str!("../data/sysvar-abi-0472-0ef15e64.tsv");
const ABI_TSV_0473: &str = include_str!("../data/sysvar-abi-0473-2f9d3d28.tsv");
const ABI_TSV_0474: &str = include_str!("../data/sysvar-abi-0474-ba66d7ec.tsv");
const ABI_TSV_0475: &str = include_str!("../data/sysvar-abi-0475-35cc725d.tsv");
const ABI_TSV_0476: &str = include_str!("../data/sysvar-abi-0476-13a7f1f1.tsv");
const ABI_TSV_0477: &str = include_str!("../data/sysvar-abi-0477-98a3f7c7.tsv");
const ABI_TSV_0478: &str = include_str!("../data/sysvar-abi-0478-563b7c6c.tsv");
const ABI_TSV_0479: &str = include_str!("../data/sysvar-abi-0479-22755ecd.tsv");
const ABI_TSV_0480: &str = include_str!("../data/sysvar-abi-0480-23251f47.tsv");
const ABI_TSV_0481: &str = include_str!("../data/sysvar-abi-0481-0493-f7380aba.tsv");
const ABI_TSV_0494: &str = include_str!("../data/sysvar-abi-0494-185f14aa.tsv");
const ABI_TSV_0495: &str = include_str!("../data/sysvar-abi-0495-a626e40a.tsv");

#[derive(Clone, Copy, Debug, Default)]
struct AlignStats {
    matches: usize,
    substitutions: usize,
    insertions: usize,
    deletions: usize,
    cost: u32,
    shift: u64,
}

impl AlignStats {
    fn summary(self) -> String {
        format!(
            "matches={} subs={} inserts={} deletes={} cost={} shift={}",
            self.matches, self.substitutions, self.insertions, self.deletions, self.cost, self.shift
        )
    }
}

fn project_prefix(vars: &VarImage) -> Vec<(u8, Vec<u32>)> {
    let mut by_id: std::collections::BTreeMap<u16, (u8, Vec<u32>)> = std::collections::BTreeMap::new();
    for rec in vars.records.iter().filter(|r| r.kind == 1) {
        by_id
            .entry(rec.var_id)
            .or_insert_with(|| (rec.value_type, rec.dims.clone()));
    }
    let mut out = Vec::new();
    for id in 0u32.. {
        let Ok(id16) = u16::try_from(id) else { break };
        let Some((ty, dims)) = by_id.get(&id16) else { break };
        if *ty == 0 {
            break;
        }
        out.push((*ty, dims.clone()));
    }
    out
}

fn align_sysvars(
    seq: &[(u8, Vec<u32>)],
    base: &[SysVarDecl],
) -> (Vec<Option<usize>>, AlignStats) {
    const GAP: u32 = 2;
    const SUB: u32 = 1;
    const INF_COST: u32 = u32::MAX / 4;
    const INF_SHIFT: u64 = u64::MAX / 4;
    let n = seq.len();
    let m = base.len();
    let width = m + 1;
    let idx = |i: usize, j: usize| i * width + j;
    let mut dp = vec![(INF_COST, INF_SHIFT); (n + 1) * width];
    let mut bt = vec![0u8; (n + 1) * width];
    dp[idx(0, 0)] = (0, 0);
    for i in 1..=n {
        dp[idx(i, 0)] = (i as u32 * GAP, 0);
        bt[idx(i, 0)] = 1;
    }
   
   
   
    for j in 1..=m {
        dp[idx(0, j)] = (INF_COST, INF_SHIFT);
        bt[idx(0, j)] = 2;
    }
    for i in 1..=n {
        let (ty, dims) = &seq[i - 1];
        for j in 1..=m {
            let decl = &base[j - 1];
            let exact = *ty == decl.value_type && *dims == decl.dims;
           
           
           
            let change = if exact {
                0
            } else if *ty == decl.value_type {
                SUB
            } else {
                5
            };
            let prev = dp[idx(i - 1, j - 1)];
            let mut best = (
                prev.0.saturating_add(change),
                prev.1.saturating_add((i as i64 - j as i64).unsigned_abs()),
            );
            let mut op = 0u8;
            let skip_seq = dp[idx(i - 1, j)];
            let cand = (skip_seq.0.saturating_add(GAP), skip_seq.1);
            if cand < best {
                best = cand;
                op = 1;
            }
            let skip_base = dp[idx(i, j - 1)];
            let cand = (skip_base.0.saturating_add(GAP), skip_base.1);
            if cand < best {
                best = cand;
                op = 2;
            }
            dp[idx(i, j)] = best;
            bt[idx(i, j)] = op;
        }
    }
    let mut mapping = vec![None; n];
    let mut stats = AlignStats {
        cost: dp[idx(n, m)].0,
        shift: dp[idx(n, m)].1,
        ..AlignStats::default()
    };
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        match bt[idx(i, j)] {
            0 => {
                let (ty, dims) = &seq[i - 1];
                let decl = &base[j - 1];
                mapping[i - 1] = Some(j - 1);
                if *ty == decl.value_type && *dims == decl.dims {
                    stats.matches += 1;
                } else {
                    stats.substitutions += 1;
                }
                i -= 1;
                j -= 1;
            }
            1 => {
                stats.insertions += 1;
                i -= 1;
            }
            _ => {
                stats.deletions += 1;
                j -= 1;
            }
        }
    }
    (mapping, stats)
}

impl SysVarTable {
   
    pub fn from_ycd(
        ycd: &crate::ycd::YcdTable,
        path: impl Into<String>,
        sha256: impl Into<String>,
    ) -> Self {
        Self {
            decls: ycd
                .system_variables
                .iter()
                .map(|d| SysVarDecl {
                    name: d.name.clone(),
                    value_type: d.value_type,
                    dims: d.dims.clone(),
                })
                .collect(),
            source: SysVarSource::Ycd {
                path: path.into(),
                sha256: sha256.into(),
            },
            covers: String::new(),
            source_ysv_sha256: None,
            derivation: None,
        }
    }

   
   
    pub fn builtin_abi() -> Self {
        Self::from_tsv(ABI_TSV_0495, "sysvar-abi-0495.tsv")
    }

   
   
   
   
   
   
   
   
    pub fn known_profiles() -> Vec<Self> {
        vec![
            Self::from_tsv(ABI_TSV_0495, "sysvar-abi-0495-a626e40a.tsv"),
            Self::from_tsv(ABI_TSV_0494, "sysvar-abi-0494-185f14aa.tsv"),
            Self::from_tsv(ABI_TSV_0481, "sysvar-abi-0481-0493-f7380aba.tsv"),
            Self::from_tsv(ABI_TSV_0480, "sysvar-abi-0480-23251f47.tsv"),
            Self::from_tsv(ABI_TSV_0479, "sysvar-abi-0479-22755ecd.tsv"),
            Self::from_tsv(ABI_TSV_0478, "sysvar-abi-0478-563b7c6c.tsv"),
            Self::from_tsv(ABI_TSV_0477, "sysvar-abi-0477-98a3f7c7.tsv"),
            Self::from_tsv(ABI_TSV_0476, "sysvar-abi-0476-13a7f1f1.tsv"),
            Self::from_tsv(ABI_TSV_0475, "sysvar-abi-0475-35cc725d.tsv"),
            Self::from_tsv(ABI_TSV_0474, "sysvar-abi-0474-ba66d7ec.tsv"),
            Self::from_tsv(ABI_TSV_0473, "sysvar-abi-0473-2f9d3d28.tsv"),
            Self::from_tsv(ABI_TSV_0472, "sysvar-abi-0472-0ef15e64.tsv"),
            Self::from_tsv(ABI_TSV_0471, "sysvar-abi-0471-91a558a9.tsv"),
            Self::from_tsv(ABI_TSV_0470, "sysvar-abi-0470-aab15df0.tsv"),
            Self::from_tsv(ABI_TSV_0466, "sysvar-abi-0466-79b8669d.tsv"),
            Self::from_tsv(ABI_TSV_0465, "sysvar-abi-0465-fbaf84e2.tsv"),
            Self::from_tsv(ABI_TSV_0464, "sysvar-abi-0464-190ac8df.tsv"),
            Self::from_tsv(ABI_TSV_0463, "sysvar-abi-0463-13789d04.tsv"),
            Self::from_tsv(ABI_TSV_0462, "sysvar-abi-0462-e96801fb.tsv"),
            Self::from_tsv(ABI_TSV_0460, "sysvar-abi-0460-0461-f6f00119.tsv"),
            Self::from_tsv(ABI_TSV_0455, "sysvar-abi-0455-0459-1ef473cf.tsv"),
            Self::from_tsv(ABI_TSV_0453, "sysvar-abi-0453-0454-5e57c9ca.tsv"),
            Self::from_tsv(ABI_TSV_0452, "sysvar-abi-0452-02bb60dc.tsv"),
            Self::from_tsv(ABI_TSV_0451, "sysvar-abi-0451-2caf6952.tsv"),
            Self::from_tsv(ABI_TSV_0450, "sysvar-abi-0450-ad2025bf.tsv"),
            Self::from_tsv(ABI_TSV_0292, "sysvar-abi-0292-e7016b1e.tsv"),
            Self::from_tsv(ABI_TSV_0255, "sysvar-abi-0255-81a05c0c.tsv"),
        ]
    }

   
   
   
   
   
   
   
   
   
   
   
   
   
   
    pub fn select_for(vars: &VarImage) -> Result<Self, yu_log::Diag> {
        let profiles = Self::known_profiles();
        let prefix_len = project_prefix(vars).len();
        let mut failures = Vec::new();

       
        let mut exact = Vec::new();
        for table in &profiles {
            match table.verify_against_ysvr(vars) {
                Ok(()) => {
                    if table.covers_version(vars.version) {
                        return Ok(table.clone());
                    }
                    exact.push(table.clone());
                }
                Err(d) => failures.push(format!(
                    "{}: {}",
                    table.source_name(),
                    d.detail.trim_start_matches("system variable ABI validation failed:")
                )),
            }
        }
        if let Some(table) = exact.into_iter().next() {
            return Ok(table);
        }

       
       
        let mut derived: Vec<(u32, u32, u64, usize, Self)> = Vec::new();
        for (idx, base) in profiles.iter().enumerate() {
            match Self::derive_from(base, vars) {
                Some((table, stats)) => {
                    let distance = base.version_distance(vars.version);
                    derived.push((distance, stats.cost, stats.shift, idx, table));
                }
                None => failures.push(format!(
                    "{}: structural alignment does not hold (first {prefix_len} entries)",
                    base.source_name()
                )),
            }
        }
        derived.sort_by_key(|(d, c, s, idx, _)| (*d, *c, *s, *idx));
        if let Some((d, c, sh, _, table)) = derived.first() {
            let first = (*d, *c, *sh);
            let unique = derived
                .get(1)
                .is_none_or(|(d2, c2, s2, _, _)| (*d2, *c2, *s2) != first);
            if unique {
                return Ok(table.clone());
            }
            failures.push(format!(
                "structural alignment has {} tied candidates; refusing to guess",
                derived
                    .iter()
                    .filter(|(d2, c2, s2, _, _)| (*d2, *c2, *s2) == first)
                    .count()
            ));
        }

       
        let mut partial: Vec<(usize, Self)> = Vec::new();
        for table in &profiles {
            let (wrong, missing) = table.diff_counts(vars);
            if wrong == 0 && missing > 0 {
                partial.push((missing, table.clone()));
            }
        }
        const MAX_TOLERATED_MISSING: usize = 2;
        partial.sort_by_key(|(missing, _)| *missing);
        if let Some((missing, table)) = partial.first() {
            let unique = partial.get(1).is_none_or(|(m, _)| *m > *missing);
            if *missing <= MAX_TOLERATED_MISSING && unique {
                return Ok(table.clone());
            }
        }

       
        Err(diag::fatal(
            code::table::VERSION,
            Boundary::Table,
            format!(
                "the project's ysv.ybn system-variable fingerprint matches none of the known ABI families, and structural alignment has no uniquely decidable candidate; this build needs its own ABI table (bundled YSCom.ycd or extracted from its engine exe). Per-family mismatches: {} (A5: no guessing)",
                failures.join(" | ")
            ),
        )
        .at_table("ysv.ybn"))
    }

   
   
   
   
   
   
   
   
    fn name_path_insertions(decls: &mut [SysVarDecl]) {
        let Some(project) = decls.iter().position(|d| d.name == "_PROJECT_PATH") else {
            return;
        };
        let Some(version) = decls
            .iter()
            .skip(project + 1)
            .position(|d| d.name == "_SYSTEM_VERSION")
            .map(|k| project + 1 + k)
        else {
            return;
        };
        if version <= project + 1 {
            return;
        }
        let inserted: Vec<usize> = (project + 1..version)
            .filter(|&i| decls[i].name.starts_with("_SYSVAR_"))
            .collect();
       
        if inserted.len() != version - project - 1 || inserted.len() > 3 {
            return;
        }
        if inserted.iter().any(|&i| decls[i].value_type != 3) {
            return;
        }
        for (k, &id) in inserted.iter().enumerate() {
            decls[id].name = ["_SAVE_PATH", "_APPDATA_PATH", "_PERSONAL_PATH"][k].to_string();
        }
    }

   
   
   
   
   
    fn derive_from(base: &Self, vars: &VarImage) -> Option<(Self, AlignStats)> {
        let seq = project_prefix(vars);
        if seq.is_empty() {
            return None;
        }
       
       
        let limit = (seq.len() + 64).min(base.decls.len());
        let (mapping, stats) = align_sysvars(&seq, &base.decls[..limit]);
       
       
       
       
        if stats.substitutions > 4 {
            return None;
        }
        let mut decls = Vec::with_capacity(seq.len());
        for (id, (ty, dims)) in seq.iter().enumerate() {
            let name = match mapping.get(id).copied().flatten() {
                Some(j) => base.decls[j].name.clone(),
                None => format!("_SYSVAR_{id:04}"),
            };
            decls.push(SysVarDecl {
                name,
                value_type: *ty,
                dims: dims.clone(),
            });
        }
        Self::name_path_insertions(&mut decls);
        let mut fingerprint = Vec::new();
        for (ty, dims) in &seq {
            fingerprint.push(*ty);
            fingerprint.push(dims.len() as u8);
            for d in dims {
                fingerprint.extend_from_slice(&d.to_le_bytes());
            }
        }
        let table = Self {
            decls,
            source: base.source.clone(),
            covers: format!("{:04}", vars.version),
            source_ysv_sha256: Some(sha256_hex(&fingerprint)),
            derivation: Some(format!(
                "structurally aligned to {} ({})",
                base.source_name(),
                stats.summary()
            )),
        };
       
        if table.verify_against_ysvr(vars).is_err() {
            return None;
        }
        Some((table, stats))
    }

   
    #[must_use]
    pub fn covers_version(&self, version: u32) -> bool {
        let Some(rest) = self.covers.split_once('-') else {
            return self.covers.parse::<u32>().is_ok_and(|v| v == version);
        };
        let (lo, hi) = rest;
        match (lo.trim().parse::<u32>(), hi.trim().parse::<u32>()) {
            (Ok(lo), Ok(hi)) => (lo..=hi).contains(&version),
            _ => false,
        }
    }

   
    fn version_distance(&self, version: u32) -> u32 {
        if self.covers.is_empty() {
            return u32::MAX / 4;
        }
        if let Some((lo, hi)) = self.covers.split_once('-') {
            let (Ok(lo), Ok(hi)) = (lo.trim().parse::<u32>(), hi.trim().parse::<u32>()) else {
                return u32::MAX / 4;
            };
            if (lo..=hi).contains(&version) {
                0
            } else {
                version.saturating_sub(hi).max(lo.saturating_sub(version))
            }
        } else {
            self.covers
                .trim()
                .parse::<u32>()
                .map(|v| v.abs_diff(version))
                .unwrap_or(u32::MAX / 4)
        }
    }

   
    #[must_use]
    pub fn diff_counts(&self, vars: &VarImage) -> (usize, usize) {
        let mut wrong = 0usize;
        let mut present = vec![false; self.len()];
        for rec in vars.records.iter().filter(|r| r.kind == 1) {
            let id = rec.var_id as usize;
            if id >= self.len() {
                continue;
            }
            let decl = &self.decls[id];
            if rec.value_type != decl.value_type || rec.dims != decl.dims {
                wrong += 1;
            }
            present[id] = true;
        }
        let missing = present.iter().filter(|hit| !**hit).count();
        (wrong, missing)
    }

   
    #[must_use]
    pub fn missing_ids(&self, vars: &VarImage) -> Vec<u32> {
        let present: std::collections::BTreeSet<u32> = vars
            .records
            .iter()
            .filter(|r| r.kind == 1)
            .map(|r| u32::from(r.var_id))
            .collect();
        (0..self.len() as u32)
            .filter(|id| !present.contains(id))
            .collect()
    }

   
    #[must_use]
    pub fn describe(&self) -> String {
        let base = if let Some(ysv_sha) = &self.source_ysv_sha256 {
            match &self.source {
                SysVarSource::AbiProfile { name, .. } => format!(
                    "engine ABI profile {name} (derived from project ysv fingerprint {ysv_sha})"
                ),
                other => other.describe(),
            }
        } else {
            self.source.describe()
        };
        let base = if self.covers.is_empty() {
            base
        } else {
            format!("{base} covers={}", self.covers)
        };
        match &self.derivation {
            Some(extra) => format!("{base} [{extra}]"),
            None => base,
        }
    }

   
    pub fn source_name(&self) -> &str {
        match &self.source {
            SysVarSource::Ycd { .. } => "project YSCom.ycd",
            SysVarSource::AbiProfile { name, .. } => name,
        }
    }

   
   
    pub fn from_tsv_text(text: &str, name: &'static str) -> Self {
        Self::from_tsv(text, name)
    }

    fn from_tsv(text: &str, name: &'static str) -> Self {
        let mut decls = Vec::new();
        let mut sha = String::new();
        let mut covers = String::new();
        let mut source_ysv_sha256 = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("# source_ycd_sha256\t") {
                sha = rest.trim().to_string();
                continue;
            }
            if let Some(rest) = line.strip_prefix("# source_ysv_sha256\t") {
                source_ysv_sha256 = Some(rest.trim().to_string());
                continue;
            }
            if let Some(rest) = line.strip_prefix("# covers\t") {
                covers = rest.trim().to_string();
                continue;
            }
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.split('\t');
            let Some(_id) = parts.next() else { continue };
            let Some(name) = parts.next() else { continue };
            let Some(ty) = parts.next() else { continue };
            let dims = parts.next().unwrap_or("");

            decls.push(SysVarDecl {
                name: name.to_string(),
                value_type: ty.parse().unwrap_or(0),

                dims: if dims.trim().is_empty() {
                    Vec::new()
                } else {
                    dims.split(',')
                        .filter_map(|d| d.trim().parse().ok())
                        .collect()
                },
            });
        }
        if covers.is_empty() {
           
           
            covers = name
                .strip_prefix("sysvar-abi-")
                .and_then(|r| r.strip_suffix(".tsv"))
                .map(|r| r.split('-').next().unwrap_or(r).to_string())
                .unwrap_or_default();

        }
        Self {
            decls,
            source: SysVarSource::AbiProfile { name, sha256: sha },
            covers,
            source_ysv_sha256,
            derivation: None,
        }
    }

    pub fn id(&self, name: &str) -> Option<u16> {
        self.decls
            .iter()
            .position(|d| d.name == name)
            .map(|i| i as u16)
    }

    pub fn get(&self, id: u16) -> Option<&SysVarDecl> {
        self.decls.get(id as usize)
    }

    pub fn len(&self) -> usize {
        self.decls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.decls.is_empty()
    }

   
   
   
   
   
   
   
   
   
    pub fn verify_against_ysvr(&self, vars: &VarImage) -> Result<(), yu_log::Diag> {
        let mut seen = vec![false; self.len()];
        for rec in vars.records.iter().filter(|r| r.kind == 1) {
            let id = rec.var_id as usize;
            if id >= self.len() {
                continue;
            }
            let decl = &self.decls[id];
            if rec.value_type != decl.value_type || rec.dims != decl.dims {
                return Err(mismatch(format!(
                    "id {id} ({}) mismatch: ABI(type {}, dims {:?}) vs ysv(type {}, dims {:?});                     the project's engine ABI differs from this table's version",
                    decl.name, decl.value_type, decl.dims, rec.value_type, rec.dims
                )));
            }
            seen[id] = true;
        }
        if let Some(missing) = seen.iter().position(|hit| !hit) {
            return Err(mismatch(format!(
                "id {missing} ({}) has no mirror record in ysv",
                self.decls[missing].name
            )));
        }
        Ok(())
    }

   
   
   
   
    #[must_use]
    pub fn appended_ids(&self, vars: &VarImage) -> Vec<u32> {
        let mut out: Vec<u32> = vars
            .records
            .iter()
            .filter(|r| r.kind == 1 && (r.var_id as usize) >= self.len())
            .map(|r| u32::from(r.var_id))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

fn mismatch(detail: String) -> yu_log::Diag {
    diag::fatal(
        code::table::VERSION,
        Boundary::Table,
        format!("system variable ABI validation failed: {detail} (DIV-RT-016)"),
    )
    .at_table("ysv.ybn")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
   
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = bytes.to_vec();
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h;
        for i in 0..64 {
            let s1 = a[4].rotate_right(6) ^ a[4].rotate_right(11) ^ a[4].rotate_right(25);
            let ch = (a[4] & a[5]) ^ (!a[4] & a[6]);
            let t1 = a[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a[0].rotate_right(2) ^ a[0].rotate_right(13) ^ a[0].rotate_right(22);
            let maj = (a[0] & a[1]) ^ (a[0] & a[2]) ^ (a[1] & a[2]);
            let t2 = s0.wrapping_add(maj);
            a[7] = a[6];
            a[6] = a[5];
            a[5] = a[4];
            a[4] = a[3].wrapping_add(t1);
            a[3] = a[2];
            a[2] = a[1];
            a[1] = a[0];
            a[0] = t1.wrapping_add(t2);
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(a[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn builtin_abi_has_expected_shape() {
        let t = SysVarTable::builtin_abi();
        assert_eq!(t.len(), 548, "the 0.495 ABI table has 548 entries");
        assert_eq!(t.id("_TIME"), Some(0));
        assert_eq!(t.id("_PAI"), Some(10));
        assert_eq!(t.id("_LC"), Some(48));
        assert_eq!(t.id("_PINT"), Some(53));
        assert_eq!(t.id("_KEY_A"), Some(167));
        assert_eq!(t.id("_KEY_ANY"), Some(275));
        assert_eq!(t.get(48).unwrap().value_type, 1);
        assert!(matches!(t.source, SysVarSource::AbiProfile { .. }));
    }

   
    fn image_from(table: &SysVarTable) -> VarImage {
        let records = table
            .decls
            .iter()
            .enumerate()
            .map(|(i, d)| crate::tables::VarRecord {
                kind: 1,
                group: 0,
                script_id: 0,
                var_id: i as u16,
                value_type: d.value_type,
                dims: d.dims.clone(),
                init: crate::tables::VarInit::None,
            })
            .collect();
        VarImage {
            version: 495,
            records,
        }
    }

   
    #[test]
    fn fingerprint_selects_each_known_family() {
        let profiles = SysVarTable::known_profiles();
        assert!(profiles.len() >= 4, "at least the 0292/0466/0479/0495 four families");
        for p in &profiles {
            let vars = image_from(p);
            let sel = SysVarTable::select_for(&vars)
                .unwrap_or_else(|e| panic!("the {} fingerprint should self-select: {e}", p.source_name()));
           
            assert_eq!(
                sel.decls
                    .iter()
                    .map(|d| (&d.name, d.value_type, &d.dims))
                    .collect::<Vec<_>>(),
                p.decls
                    .iter()
                    .map(|d| (&d.name, d.value_type, &d.dims))
                    .collect::<Vec<_>>(),
                "{} was assigned to the different-content {}",
                p.source_name(),
                sel.source_name()
            );
        }
    }

   
    #[test]
    fn fingerprint_rejects_unknown_and_lists_reasons() {
        let mut vars = image_from(&SysVarTable::builtin_abi());
       
        for rec in vars.records.iter_mut().take(10) {
            rec.dims = vec![99];
        }
        let e = SysVarTable::select_for(&vars).expect_err("a mismatch must be rejected");
        assert_eq!(e.code, "table.version");
        for name in ["0292", "0466", "0479", "0495"] {
            assert!(
                e.detail.contains(name),
                "the mismatch reason must contain the family name {name}: {}",
                e.detail
            );
        }
    }

   
    #[test]
    fn identical_tables_prefer_matching_version() {
        let base = SysVarTable::builtin_abi();
        let mut vars = image_from(&base);
        vars.version = 494;
        let sel = SysVarTable::select_for(&vars).expect("version should select 0494");
        assert_eq!(sel.source_name(), "sysvar-abi-0494-185f14aa.tsv");
        vars.version = 495;
        let sel = SysVarTable::select_for(&vars).expect("version should select 0495");
        assert_eq!(sel.source_name(), "sysvar-abi-0495-a626e40a.tsv");
    }

   
   
    #[test]
    fn single_slot_shape_change_is_derived() {
        let base = SysVarTable::builtin_abi();
        let mut vars = image_from(&base);
        vars.records[50].dims = Vec::new();
        let sel = SysVarTable::select_for(&vars).expect("a single-slot retyped variant should derive");
        assert_eq!(sel.get(50).unwrap().name, base.get(50).unwrap().name);
        assert!(sel.get(50).unwrap().dims.is_empty());
        assert!(sel.derivation.is_some(), "a derived table must record its baseline/stats");
    }

   
   
   
    #[test]
    fn beta3_commercial_insertion_is_derived() {
        let base = SysVarTable::from_tsv(ABI_TSV_0292, "sysvar-abi-0292-e7016b1e.tsv");
        let mut records = Vec::new();
        for id in 0..52usize {
            let d = &base.decls[id];
            records.push(rec(id as u16, d.value_type, d.dims.clone()));
        }
        records.push(rec(52, 3, Vec::new()));
        for id in 52..60usize {
            let d = &base.decls[id];
            records.push(rec((id + 1) as u16, d.value_type, d.dims.clone()));
        }
        let vars = VarImage { version: 290, records };
        let sel = SysVarTable::select_for(&vars).expect("the 0.290 variant should derive");
        assert_eq!(sel.covers, "0290");
        assert_eq!(
            sel.get(52).unwrap().name,
            "_SAVE_PATH",
            "STR insertion slots after `_PROJECT_PATH` follow the official slot naming"
        );
        assert_eq!(sel.get(53).unwrap().name, "_SYSTEM_VERSION");
        assert_eq!(sel.get(54).unwrap().name, "_SCREEN_COLOR");
        assert!(sel.derivation.as_deref().is_some_and(|d| d.contains("0292")));
    }

   
   
   
    #[test]
    fn beta2_commercial_block_removal_is_derived() {
        let base = SysVarTable::from_tsv(ABI_TSV_0255, "sysvar-abi-0255-81a05c0c.tsv");
        let mut records = Vec::new();
        let mut next = 0u16;
        for (id, d) in base.decls.iter().enumerate() {
            if (211..=242).contains(&id) || (375..=406).contains(&id) {
                continue;
            }
            let mut dims = d.dims.clone();
            if id == 14 {
                dims = vec![1024];
            }
            records.push(rec(next, d.value_type, dims));
            next += 1;
        }
        let vars = VarImage { version: 263, records };
        let sel = SysVarTable::select_for(&vars).expect("the 0.263 variant should derive");
        assert_eq!(sel.covers, "0263");
        assert_eq!(sel.get(210).unwrap().name, "_PAD_RIGHT");
        assert_eq!(sel.get(211).unwrap().name, "_PAD_BUTTON");
        assert_eq!(sel.get(212).unwrap().name, "_MOUSENUM_L");
        assert_eq!(sel.get(339).unwrap().name, "_PADNUM_UP");
        assert_eq!(sel.get(343).unwrap().name, "_PADNUM_BUTTON");
        assert_eq!(sel.get(14).unwrap().name, "_DROPFILE");
        assert_eq!(sel.get(14).unwrap().dims, vec![1024]);
    }

    fn rec(id: u16, ty: u8, dims: Vec<u32>) -> crate::tables::VarRecord {
        crate::tables::VarRecord {
            kind: 1,
            group: 0,
            script_id: 0,
            var_id: id,
            value_type: ty,
            dims,
            init: crate::tables::VarInit::None,
        }
    }

   
   
    #[test]
    fn trailing_extra_records_keep_newest_family() {
        let mut vars = image_from(&SysVarTable::builtin_abi());
        for extra in 0..3u16 {
            vars.records.push(crate::tables::VarRecord {
                kind: 1,
                group: 0,
                script_id: 0,
                var_id: 548 + extra,
                value_type: 1,
                dims: Vec::new(),
                init: crate::tables::VarInit::None,
            });
        }
        let sel = SysVarTable::select_for(&vars).expect("prefix matching should pass");
        assert!(
            sel.len() >= 548,
            "should select 0495 or a newer family: {}",
            sel.source_name()
        );
    }
}
