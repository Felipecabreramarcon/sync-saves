# Bolt's Journal

## Critical Learnings

## 2026-02-06 - Zustand Selector Anti-pattern
**Learning:** `const { slice } = useStore()` subscribes to the *entire* state, causing re-renders on any store update. In `RecentActivity`, this caused re-renders when `isLoading` or metrics changed.
**Action:** Always use specific selectors `useStore(s => s.slice)` for components that only need a subset of state.
