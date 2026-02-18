pub fn filter_items(labels: &[String], query: &str) -> Vec<usize> {
    if query.is_empty() {
        return (0..labels.len()).collect();
    }

    let query_lower = query.to_ascii_lowercase();
    labels
        .iter()
        .enumerate()
        .filter(|(_, label)| label.to_ascii_lowercase().contains(&query_lower))
        .map(|(index, _)| index)
        .collect()
}
