# Bolt's Journal

## Critical Learnings

## 2025-02-03 - Zustand Selector Optimization
**Learning:** Subscribing to the entire Zustand store (`const { slice } = useStore()`) triggers re-renders on *every* store update, even if the consumed slice hasn't changed. This caused unnecessary re-renders in the `RecentActivity` component when unrelated store state (like download progress) changed.
**Action:** Always use specific selectors (`useStore(state => state.slice)`) to isolate component updates. For derived state or complex objects, use `useShallow` or `useMemo`.
