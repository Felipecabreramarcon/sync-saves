import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useAuthStore } from '@/stores/authStore';
import { useSyncStore } from '@/stores/syncStore';
import { toast } from '@/stores/toastStore';

const RETRY_INTERVAL_MS = 60_000;

export function useAutoSync() {
  const userId = useAuthStore((state) => state.isLoading ? undefined : state.user?.id);
  const performSync = useSyncStore((state) => state.performSync);

  useEffect(() => {
    if (!userId) return;

    let disposed = false;
    let unlisten: (() => void) | undefined;
    const inProgress = new Set<number>();

    const processBackup = async (id: number, gameId: string) => {
      if (disposed || inProgress.has(id)) return;
      inProgress.add(id);
      try {
        const result = await performSync(gameId, { userId });
        if (!result?.success) return;
        await invoke('complete_auto_backup', { userId, id });
        if (!disposed && !result.skipped) await sendDesktopNotification();
      } catch (error) {
        console.warn('Automatic backup remains queued:', error);
      } finally {
        inProgress.delete(id);
      }
    };

    const retryPending = async () => {
      try {
        const jobs = await invoke<[number, string][]>('get_pending_auto_backups', { userId });
        await Promise.all(jobs.map(([id, gameId]) => processBackup(id, gameId)));
      } catch (error) {
        if (!disposed) console.warn('Could not load pending backups:', error);
      }
    };

    const setup = async () => {
      const { listen } = await import('@tauri-apps/api/event');
      const removeListener = await listen<string>('sync-required', async ({ payload: gameId }) => {
        if (disposed) return;
        try {
          const id = await invoke<number>('queue_auto_backup', { userId, gameId });
          await processBackup(id, gameId);
        } catch (error) {
          console.warn('Could not queue automatic backup:', error);
          if (!disposed) toast.error('Auto-Sync Failed', 'Could not queue the backup');
        }
      });
      if (disposed) removeListener();
      else {
        unlisten = removeListener;
        void retryPending();
      }
    };

    void setup().catch((error) => {
      if (!disposed) console.warn('Could not start automatic sync listener:', error);
    });
    const retryTimer = setInterval(retryPending, RETRY_INTERVAL_MS);

    return () => {
      disposed = true;
      clearInterval(retryTimer);
      unlisten?.();
    };
  }, [performSync, userId]);
}
/**
 * Sends a desktop notification if enabled in settings and permission is granted.
 */
async function sendDesktopNotification(): Promise<void> {
  try {
    const { getAppSettings } = await import('@/lib/tauri');
    const settings = await getAppSettings();

    if (!settings.desktop_notifications) return;

    const { isPermissionGranted, requestPermission, sendNotification } = 
      await import('@tauri-apps/plugin-notification');
    
    let permission = await isPermissionGranted();
    if (!permission) {
      permission = (await requestPermission()) === 'granted';
    }

    if (permission) {
      sendNotification({
        title: 'Sync Saves: Auto-Backup',
        body: 'Your save for this game has been successfully backed up to the cloud!',
        icon: 'cloud',
      });
    }
  } catch (e) {
    // Silently fail - notifications are non-critical
    console.warn('Failed to send desktop notification:', e);
  }
}
