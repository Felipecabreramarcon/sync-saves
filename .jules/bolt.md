# Bolt's Journal

## Critical Learnings

## 2024-05-22 - Date Sorting Optimization
**Learning:** ISO 8601 date strings can be sorted lexicographically. Creating `new Date()` objects inside sort comparators (O(N log N)) causes significant allocation overhead.
**Action:** Use direct string comparison `a > b` for ISO date strings in sort functions to improve performance.
