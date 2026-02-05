# Bolt's Journal

## Critical Learnings

## 2026-02-05 - Component Memoization & Date Sorting
**Learning:** Zustand selectors (`useStore(state => state.slice)`) are critical for performance. Destructuring (`const { slice } = useStore()`) triggers re-renders on *any* store update.
**Action:** Always use specific selectors for Zustand hooks.

## 2026-02-05 - JSDOM Test Mismatch
**Learning:** `window.location` in JSDOM/Vitest environment has strict typing that conflicts with some assignments.
**Action:** Use `// @ts-expect-error` when mocking `window.location` in tests if types conflict.
