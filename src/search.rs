//! Recherche en mémoire : insensible à la casse et aux accents, classée par
//! pertinence, avec correction des fautes de frappe quand rien ne correspond.

use crate::store::Note;
use memchr::memmem;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

fn fold_char(c: char, out: &mut String) {
    let c = match c {
        '\u{300}'..='\u{36f}' => return, // accents combinants
        '’' | '‘' | 'ʼ' => '\'',
        '\u{a0}' | '\u{202f}' => ' ',
        c => c,
    };
    for c in c.to_lowercase() {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'ď' | 'đ' => out.push('d'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => out.push('e'),
            'ğ' => out.push('g'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => out.push('i'),
            'ł' => out.push('l'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ř' => out.push('r'),
            'ś' | 'š' | 'ş' | 'ș' => out.push('s'),
            'ť' | 'ţ' | 'ț' => out.push('t'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ź' | 'ž' | 'ż' => out.push('z'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            '\u{307}' => {}
            c => out.push(c),
        }
    }
}

pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    text.chars().for_each(|c| fold_char(c, &mut out));
    out
}

/// Positions (en octets, dans le texte d'origine) des termes trouvés.
pub fn highlights(text: &str, terms: &[String]) -> Vec<Range<usize>> {
    const MAX: usize = 1000;
    if terms.is_empty() {
        return Vec::new();
    }
    let mut folded = String::with_capacity(text.len());
    // Pour chaque octet plié : début et fin du caractère d'origine.
    let mut map: Vec<(u32, u32)> = Vec::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        fold_char(c, &mut folded);
        map.resize(folded.len(), (i as u32, (i + c.len_utf8()) as u32));
    }
    let mut found: Vec<Range<usize>> = Vec::new();
    for term in terms {
        let single = term.chars().count() == 1;
        found.extend(
            memmem::find_iter(folded.as_bytes(), term.as_bytes())
                .filter(|&p| !single || word_start(&folded, p))
                .take(MAX)
                .map(|p| map[p].0 as usize..map[p + term.len() - 1].1 as usize),
        );
    }
    found.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(found.len());
    for r in found {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

fn word_start(s: &str, pos: usize) -> bool {
    s[..pos].chars().next_back().is_none_or(|c| !c.is_alphanumeric())
}

fn word_end(s: &str, pos: usize) -> bool {
    s[pos..].chars().next().is_none_or(|c| !c.is_alphanumeric())
}

struct Entry {
    note: Note,
    title: String,
    tags: Vec<String>,
    body: String,
}

impl Entry {
    fn new(note: Note) -> Self {
        Self {
            title: fold(note.title.trim()),
            tags: split_tags(&note.tags).map(fold).collect(),
            body: fold(&crate::markdown::without_images(&note.body)),
            note,
        }
    }

    /// Score d'un terme, ou `None` s'il est absent de la fiche.
    fn score(&self, term: &str) -> Option<u32> {
        if let Some(tag) = term.strip_prefix('#').filter(|t| !t.is_empty()) {
            return self.tags.iter().filter(|t| t.starts_with(tag)).map(|t| if t == tag { 80 } else { 50 }).max();
        }
        let mut score = 0;
        if let Some((start, whole)) = best_match(&self.title, term) {
            score += match (start, whole) {
                (true, true) => 100,
                (true, false) => 70,
                _ => 30,
            };
            if self.title.starts_with(term) {
                score += 30;
            }
        }
        score += self
            .tags
            .iter()
            .filter_map(|t| if t == term { Some(60) } else if t.starts_with(term) { Some(40) } else { None })
            .max()
            .unwrap_or(0);
        if let Some((start, whole)) = best_match(&self.body, term) {
            score += match (start, whole) {
                (true, true) => 12,
                (true, false) => 8,
                _ => 3,
            };
        }
        (score > 0).then_some(score)
    }
}

/// Meilleure occurrence : (début de mot, mot entier).
fn best_match(hay: &str, term: &str) -> Option<(bool, bool)> {
    let mut best = None;
    for p in memmem::find_iter(hay.as_bytes(), term.as_bytes()).take(50) {
        let start = word_start(hay, p);
        let whole = start && word_end(hay, p + term.len());
        if whole {
            return Some((true, true));
        }
        best = best.max(Some((start, false)));
    }
    best
}

pub fn split_tags(tags: &str) -> impl Iterator<Item = &str> {
    tags.split([',', ';', ' ', '#']).map(str::trim).filter(|t| !t.is_empty())
}

#[derive(Default)]
pub struct Hits {
    pub ids: Vec<i64>,
    /// Termes à surligner (pliés).
    pub terms: Vec<String>,
    /// Vrai si la requête a dû être corrigée.
    pub corrected: bool,
}

#[derive(Default)]
pub struct Index {
    entries: HashMap<i64, Entry>,
    vocabulary: OnceCell<BTreeSet<String>>,
}

impl Index {
    pub fn new(notes: Vec<Note>) -> Self {
        Self { entries: notes.into_iter().map(|n| (n.id, Entry::new(n))).collect(), ..Default::default() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn get(&self, id: i64) -> Option<&Note> {
        self.entries.get(&id).map(|e| &e.note)
    }

    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.entries.values().map(|e| &e.note)
    }

    pub fn upsert(&mut self, note: Note) {
        self.entries.insert(note.id, Entry::new(note));
        self.vocabulary.take();
    }

    pub fn remove(&mut self, id: i64) {
        self.entries.remove(&id);
        self.vocabulary.take();
    }

    /// Une requête vide renvoie toutes les fiches : épinglées, puis récentes.
    pub fn search(&self, query: &str) -> Hits {
        let terms: Vec<String> = fold(query).split_whitespace().map(String::from).collect();
        let ids = self.run(&terms);
        if ids.is_empty() && !terms.is_empty() {
            if let Some(fixed) = self.correct(&terms) {
                let ids = self.run(&fixed);
                if !ids.is_empty() {
                    return Hits { ids, terms: highlightable(fixed), corrected: true };
                }
            }
        }
        Hits { ids, terms: highlightable(terms), corrected: false }
    }

    fn run(&self, terms: &[String]) -> Vec<i64> {
        let phrase = (terms.len() > 1).then(|| terms.join(" "));
        let mut hits: Vec<(u32, bool, i64, i64)> = self
            .entries
            .values()
            .filter_map(|e| {
                let mut score = 0;
                for term in terms {
                    score += e.score(term)?;
                }
                if let Some(p) = &phrase {
                    if e.title.contains(p.as_str()) {
                        score += 100;
                    } else if memmem::find(e.body.as_bytes(), p.as_bytes()).is_some() {
                        score += 40;
                    }
                }
                Some((score, e.note.pinned, e.note.updated, e.note.id))
            })
            .collect();
        hits.sort_unstable_by(|a, b| b.cmp(a));
        hits.into_iter().map(|h| h.3).collect()
    }

    /// Remplace chaque terme inconnu par le mot connu le plus proche.
    fn correct(&self, terms: &[String]) -> Option<Vec<String>> {
        let vocabulary = self.vocabulary.get_or_init(|| {
            let mut words = BTreeSet::new();
            for e in self.entries.values() {
                for text in [&e.title, &e.body].into_iter().chain(&e.tags) {
                    for w in text.split(|c: char| !c.is_alphanumeric()) {
                        if (3..=40).contains(&w.len()) && !words.contains(w) {
                            words.insert(w.to_owned());
                        }
                    }
                }
            }
            words
        });
        let mut changed = false;
        let fixed = terms
            .iter()
            .map(|term| {
                let len = term.chars().count();
                if len < 4 || term.starts_with('#') || vocabulary.iter().any(|w| w.contains(term.as_str())) {
                    return Some(term.clone());
                }
                let max = if len >= 8 { 2 } else { 1 };
                let t: Vec<char> = term.chars().collect();
                let (_, best) = vocabulary
                    .iter()
                    .filter_map(|w| {
                        let w_chars: Vec<char> = w.chars().collect();
                        let d = prefix_distance(&t, &w_chars, max)?;
                        Some(((d, w_chars.len().abs_diff(len)), w))
                    })
                    .min()?;
                changed = true;
                Some(best.clone())
            })
            .collect::<Option<Vec<_>>>()?;
        changed.then_some(fixed)
    }
}

fn highlightable(mut terms: Vec<String>) -> Vec<String> {
    for t in &mut terms {
        if t.len() > 1 && t.starts_with('#') {
            t.remove(0);
        }
    }
    terms
}

/// Distance d'édition (avec transpositions) entre `a` et le meilleur préfixe
/// de `b`, pour que la correction marche aussi en cours de frappe.
fn prefix_distance(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if b.len() + max < a.len() {
        return None;
    }
    let b = &b[..b.len().min(a.len() + max)];
    let mut before = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (prev[j - 1] + cost).min(prev[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        if row.iter().min() > Some(&max) {
            return None;
        }
        before = std::mem::replace(&mut prev, row);
    }
    prev.into_iter().min().filter(|&d| d <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: i64, title: &str, tags: &str, body: &str) -> Note {
        Note { id, title: title.into(), tags: tags.into(), body: body.into(), created: id, updated: id, pinned: false }
    }

    fn index() -> Index {
        Index::new(vec![
            note(1, "Procédure de congés", "rh", "Faire la demande sur le portail avant le 15."),
            note(2, "Accès VPN", "réseau, info", "Serveur vpn.exemple.fr, puis redémarrer."),
            note(3, "Contacts RH", "rh contact", "Pour les congés : poste 4512"),
            note(4, "Imprimante", "info", "Le cœur du problème vient souvent du VPN."),
        ])
    }

    #[test]
    fn ignores_accents_and_case() {
        assert_eq!(index().search("CONGES").ids, [1, 3]);
        assert_eq!(index().search("coeur").ids, [4]);
        // é décomposé (e + accent combinant)
        assert_eq!(index().search("proce\u{301}dure").ids, [1]);
    }

    #[test]
    fn title_beats_body_and_all_terms_required() {
        assert_eq!(index().search("vpn").ids, [2, 4]);
        assert_eq!(index().search("vpn redem").ids, [2]);
        assert!(index().search("vpn conges").ids.is_empty());
    }

    #[test]
    fn tags_filter() {
        assert_eq!(index().search("#info").ids, [4, 2]);
        assert_eq!(index().search("#rh poste").ids, [3]);
    }

    #[test]
    fn empty_query_lists_recent_first() {
        assert_eq!(index().search("  ").ids, [4, 3, 2, 1]);
    }

    #[test]
    fn pinned_notes_come_first() {
        let mut i = index();
        i.upsert(Note { pinned: true, ..note(2, "Accès VPN", "Réseau, info", "") });
        assert_eq!(i.search("").ids, [2, 4, 3, 1]);
    }

    #[test]
    fn corrects_typos() {
        for q in ["imprimnate", "imprmante", "inprim"] {
            let hits = index().search(q);
            assert_eq!(hits.ids, [4], "{q}");
            assert!(hits.corrected);
            assert_eq!(hits.terms, ["imprimante"]);
        }
        assert!(index().search("zzzzzz").ids.is_empty());
    }

    #[test]
    fn index_updates() {
        let mut i = index();
        i.search("imprmante");
        i.upsert(note(4, "Scanner", "", ""));
        assert!(i.search("imprmante").ids.is_empty());
        i.remove(2);
        assert!(i.search("vpn").ids.is_empty());
    }

    #[test]
    fn highlights_map_to_original_text() {
        let text = "Le Cœur des CONGÉS, congés";
        let got: Vec<&str> = highlights(text, &["oeu".into(), "conges".into()]).into_iter().map(|r| &text[r]).collect();
        assert_eq!(got, ["œu", "CONGÉS", "congés"]);
        // Aucun découpage au milieu d'un caractère, quelle que soit la requête.
        for t in ["s", "o", "e", "İ", "ß"] {
            for r in highlights("İstanbul Straße œ e\u{301}", &[fold(t)]) {
                let _ = &"İstanbul Straße œ e\u{301}"[r];
            }
        }
    }

    /// `cargo test --release -- --ignored --nocapture bench`
    #[test]
    #[ignore]
    fn bench() {
        let vocab: Vec<String> = (0..20_000u64).map(|i| format!("mot{:x}", i.wrapping_mul(2654435761) % 0xfffff)).collect();
        let notes = (0..10_000usize)
            .map(|i| {
                let body: Vec<&str> = (0..300).map(|j| vocab[(i * 7919 + j * j * 31) % vocab.len()].as_str()).collect();
                note(i as i64, &format!("Fiche {i} {}", vocab[i]), "rh info", &body.join(" "))
            })
            .collect();
        let index = Index::new(notes);
        let typo = format!("{}q", &vocab[5]);
        for q in ["", "m", "mot", &vocab[77], "fiche 1234", "#rh fiche 99", &typo, &typo] {
            let t = std::time::Instant::now();
            let n = index.search(q).ids.len();
            println!("{q:>16} -> {n:>5} résultats en {:?}", t.elapsed());
        }
    }
}
