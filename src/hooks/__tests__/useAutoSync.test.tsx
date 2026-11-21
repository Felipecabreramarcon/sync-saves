import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAutoSync } from '../useAutoSync';
import { useSyncStore } from '@/stores/syncStore';
import { executeSync, type SyncResult } from '@/services/syncService';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { sendNotification } from '@tauri-apps/plugin-notification';

vi.mock('@/services/syncService', () => ({ executeSync: vi.fn() }));
vi.mock('@/stores/authStore', () => ({
  useAuthStore: (select: (state: { isLoading: boolean; user: { id: string } }) => unknown) =>
    select({ isLoading: false, user: { id: 'user' } }),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@/stores/gamesStore', () => ({
  useGamesStore: {
    getState: () => ({ games: [], updateGame: vi.fn(), logActivity: vi.fn() }),
  },
}));
vi.mock('@/lib/tauri', () => ({
  getAppSettings: async () => ({ desktop_notifications: true }),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('@tauri-apps/plugin-notification', () => ({
  isPermissionGranted: async () => true,
  requestPermission: async () => 'granted',
  sendNotification: vi.fn(),
}));

describe('automatic backup notification', () => {
  let emitChange: () => Promise<void>;

  beforeEach(async () => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    useSyncStore.setState({ syncCooldowns: {} });
    let sequence = 0;
    const pending = new Map<number, string>();
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === 'queue_auto_backup') {
        pending.clear();
        pending.set(++sequence, (args as { gameId: string }).gameId);
        return sequence;
      }
      if (command === 'complete_auto_backup') {
        pending.delete((args as { id: number }).id);
        return undefined;
      }
      return [...pending];
    });
    vi.mocked(listen).mockImplementation(async (_, handler) => {
      emitChange = async () => {
        await handler({ event: 'sync-required', id: 0, payload: 'game' });
      };
      return vi.fn<() => void>();
    });
    await act(async () => { renderHook(() => useAutoSync()); });
  });

  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
  });

  it('waits for both the debounce and a confirmed upload', async () => {
    let finish!: (result: SyncResult) => void;
    vi.mocked(executeSync).mockReturnValue(new Promise((resolve) => { finish = resolve; }));

    const notification = emitChange();
    await vi.advanceTimersByTimeAsync(4_999);
    expect(executeSync).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(executeSync).toHaveBeenCalledOnce();
    expect(sendNotification).not.toHaveBeenCalled();

    finish({ success: true, message: 'Uploaded' });
    await notification;
    expect(sendNotification).toHaveBeenCalledOnce();
  });

  it.each([
    { success: false, message: 'Upload failed' },
    { success: true, skipped: true, message: 'Unchanged' },
  ])('does not announce a backup for $message', async (result) => {
    vi.mocked(executeSync).mockResolvedValue(result);
    const notification = emitChange();
    await vi.advanceTimersByTimeAsync(5_000);
    await notification;
    expect(sendNotification).not.toHaveBeenCalled();
  });

  it('coalesces changes and retains a change received during cooldown', async () => {
    vi.mocked(executeSync).mockResolvedValue({ success: true, message: 'Uploaded' });
    useSyncStore.setState({ syncCooldowns: { game: Date.now() } });
    const first = emitChange();
    const latest = emitChange();
    await first;
    await vi.advanceTimersByTimeAsync(29_999);
    expect(executeSync).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    await latest;
    expect(executeSync).toHaveBeenCalledOnce();
    expect(sendNotification).toHaveBeenCalledOnce();
  });

  it('retries a queued failure and completes the job only on success', async () => {
    vi.mocked(executeSync)
      .mockResolvedValueOnce({ success: false, message: 'Offline' })
      .mockResolvedValueOnce({ success: true, message: 'Uploaded' });

    const firstAttempt = emitChange();
    await vi.advanceTimersByTimeAsync(5_000);
    await firstAttempt;
    expect(invoke).not.toHaveBeenCalledWith('complete_auto_backup', expect.anything());
    expect(sendNotification).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(60_000);
    expect(executeSync).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenCalledWith('complete_auto_backup', { userId: 'user', id: 1 });
    expect(sendNotification).toHaveBeenCalledOnce();
  });
});
