import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, act } from '@testing-library/react';
import React, { Profiler } from 'react';
import { MemoryRouter } from 'react-router-dom';
import RecentActivity from './RecentActivity';
import { useGamesStore } from '@/stores/gamesStore';

// Mock dependencies to prevent side effects and crashes
vi.mock('@/lib/tauri-games', () => ({
  getAllGames: vi.fn().mockResolvedValue([]),
  addGame: vi.fn(),
  deleteGame: vi.fn(),
}));

vi.mock('@/lib/cloudSync', () => ({
  fetchActivitiesFromCloud: vi.fn().mockResolvedValue([]),
  sortAndDedupActivities: vi.fn((activities) => activities),
  createSyncLog: vi.fn(),
  dedupeConsecutiveActivities: vi.fn((activities) => activities),
  filterUserVisibleActivities: vi.fn((activities) => activities),
  formatBytes: vi.fn(),
  timeAgo: vi.fn(),
}));

vi.mock('@/lib/supabase', () => ({
  supabase: {
    from: vi.fn(() => ({
      select: vi.fn(() => ({
        eq: vi.fn(() => ({
          maybeSingle: vi.fn().mockResolvedValue({ data: null, error: null }),
        })),
      })),
    })),
  },
}));

vi.mock('@/lib/devices', () => ({
  registerCurrentDevice: vi.fn().mockResolvedValue({ id: 'device-1' }),
}));

vi.mock('@/stores/authStore', () => ({
  useAuthStore: {
    getState: () => ({ user: { id: 'user-1' } }),
  },
}));

// Mock framer-motion to avoid animation delays in tests
vi.mock('framer-motion', () => ({
  motion: {
    div: ({ children, ...props }: any) => <div {...props}>{children}</div>,
  },
  AnimatePresence: ({ children }: any) => <>{children}</>,
}));

describe('RecentActivity Performance', () => {
  beforeEach(() => {
    // Reset store state
    useGamesStore.setState({
      games: [],
      activities: [],
      isLoading: false,
      searchQuery: '',
      totalGames: 0,
      totalSaves: 0,
      activeDevices: 1,
      storageUsage: 0,
      deviceName: 'Test Device',
    });
  });

  it('should NOT re-render when unrelated store state changes', async () => {
    const onRender = vi.fn();

    // Seed with some activities so it renders the list, not the empty state
    useGamesStore.setState({
      activities: [
        {
          id: '1',
          game_id: 'g1',
          game_name: 'Test Game',
          action: 'upload',
          status: 'success',
          created_at: new Date().toISOString(),
        },
      ],
    });

    render(
      <MemoryRouter>
        <Profiler id="RecentActivity" onRender={onRender}>
          <RecentActivity />
        </Profiler>
      </MemoryRouter>
    );

    // Initial render might happen multiple times due to StrictMode or initial effects
    // We care about updates
    onRender.mockClear();

    // Update unrelated state
    await act(async () => {
      useGamesStore.getState().setLoading(true);
    });

    // Check renders
    // IF OPTIMIZED: should be 0 (no re-render)
    // IF NOT OPTIMIZED: will be > 0
    expect(onRender).toHaveBeenCalledTimes(0);
  });
});
