import { describe, it, expect, vi } from 'vitest';
import type { SyncActivity } from '@/stores/gamesStore';

// Mock supabase module before importing cloudSync
vi.mock('@/lib/supabase', () => ({
  supabase: {
    from: () => ({
      select: () => ({
        eq: () => ({
          maybeSingle: () => Promise.resolve({ data: null, error: null }),
        }),
      }),
    }),
  },
}));

// Now import the module under test
import { sortAndDedupActivities } from '../cloudSync';

describe('sortAndDedupActivities', () => {
  const createActivity = (id: string, createdAt: string): SyncActivity => ({
    id,
    game_id: 'game-1',
    game_name: 'Test Game',
    action: 'upload',
    status: 'success',
    created_at: createdAt,
  });

  it('should sort activities by created_at in descending order', () => {
    const activities = [
      createActivity('1', '2023-01-01T10:00:00Z'),
      createActivity('2', '2023-01-02T10:00:00Z'), // Newer
      createActivity('3', '2023-01-01T09:00:00Z'), // Older
    ];

    const sorted = sortAndDedupActivities(activities);

    expect(sorted).toHaveLength(3);
    expect(sorted[0].id).toBe('2'); // Newest first
    expect(sorted[1].id).toBe('1');
    expect(sorted[2].id).toBe('3'); // Oldest last
  });

  it('should deduplicate activities by ID', () => {
    const activities = [
      createActivity('1', '2023-01-01T10:00:00Z'),
      createActivity('1', '2023-01-01T10:00:00Z'), // Duplicate
      createActivity('2', '2023-01-02T10:00:00Z'),
    ];

    const sorted = sortAndDedupActivities(activities);

    expect(sorted).toHaveLength(2);
    expect(sorted.map(a => a.id)).toContain('1');
    expect(sorted.map(a => a.id)).toContain('2');
  });
});
