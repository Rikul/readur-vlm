import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, ErrorHelper } from '../../../services/api';
import type { UpdateVisionOcrSettings, VisionOcrSettingsResponse } from '../../../types/generated';
import { useToast } from '../../../ui';

export type VisionPatch = Partial<UpdateVisionOcrSettings>;

export interface VisionSettingsData {
  values: VisionOcrSettingsResponse | null;
  isLoading: boolean;
  loadError: string | null;
  /**
   * Merges `patch` over the saved values and sends the complete settings to `PUT /settings/vision`.
   * Saves run one at a time, each merged over the previous save's response, so two forms saved in
   * quick succession cannot undo each other. The API key is only sent when `patch` has one (omitted
   * keeps the stored key). Toasts the outcome; rejects with the server's message.
   */
  save: (patch: VisionPatch) => Promise<void>;
}

/** Loads the server-wide vision model settings (admins only). */
export function useVisionSettings(): VisionSettingsData {
  const { t } = useTranslation();
  const toast = useToast();
  const [values, setValues] = useState<VisionOcrSettingsResponse | null>(null);
  const [isLoading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const alive = useRef(true);
  // The latest saved values and the tail of the save queue, read by `save` when its turn comes
  // rather than captured at render time.
  const latest = useRef<VisionOcrSettingsResponse | null>(null);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const store = useCallback((next: VisionOcrSettingsResponse) => {
    latest.current = next;
    if (alive.current) setValues(next);
  }, []);

  useEffect(() => {
    alive.current = true;
    api
      .get<VisionOcrSettingsResponse>('/settings/vision')
      .then((response) => {
        store(response.data);
      })
      .catch(() => {
        if (alive.current) setLoadError(t('settings.vision.messages.loadFailed', 'Failed to load the vision model settings'));
      })
      .finally(() => {
        if (alive.current) setLoading(false);
      });
    return () => {
      alive.current = false;
    };
  }, [t, store]);

  const send = useCallback(
    async (patch: VisionPatch) => {
      const values = latest.current;
      if (!values) return;
      const body: UpdateVisionOcrSettings = {
        enabled: values.enabled,
        api_url: values.api_url,
        model: values.model,
        timeout_seconds: values.timeout_seconds,
        max_concurrent_requests: values.max_concurrent_requests,
        file_types: values.file_types,
        prompt: values.prompt,
        ...patch,
      };
      try {
        const response = await api.put<VisionOcrSettingsResponse>('/settings/vision', body);
        store(response.data);
      } catch (error) {
        const message =
          ErrorHelper.formatErrorForDisplay(error, true).message ||
          t('settings.vision.messages.saveFailed', 'Failed to save the vision model settings');
        toast.show({ title: message, tone: 'danger' });
        throw new Error(message);
      }
      toast.show({ title: t('settings.vision.messages.saved', 'Vision model settings saved'), tone: 'success' });
    },
    [store, t, toast],
  );

  const save = useCallback(
    (patch: VisionPatch) => {
      const run = queue.current.then(() => send(patch));
      queue.current = run.catch(() => undefined);
      return run;
    },
    [send],
  );

  return { values, isLoading, loadError, save };
}
