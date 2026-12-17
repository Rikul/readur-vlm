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
   * The API key is only sent when `patch` has one (omitted keeps the stored key). Toasts the outcome;
   * rejects with the server's message.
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

  useEffect(() => {
    alive.current = true;
    api
      .get<VisionOcrSettingsResponse>('/settings/vision')
      .then((response) => {
        if (alive.current) setValues(response.data);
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
  }, [t]);

  const save = useCallback(
    async (patch: VisionPatch) => {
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
        if (alive.current) setValues(response.data);
      } catch (error) {
        const message =
          ErrorHelper.formatErrorForDisplay(error, true).message ||
          t('settings.vision.messages.saveFailed', 'Failed to save the vision model settings');
        toast.show({ title: message, tone: 'danger' });
        throw new Error(message);
      }
      toast.show({ title: t('settings.vision.messages.saved', 'Vision model settings saved'), tone: 'success' });
    },
    [values, t, toast],
  );

  return { values, isLoading, loadError, save };
}
