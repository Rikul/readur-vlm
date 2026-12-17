import { useTranslation } from 'react-i18next';
import { Skeleton } from '../../../ui';
import { SettingGroup } from '../fold/SettingGroup';
import formStyles from '../form/form.module.css';
import { Notice } from '../shared/Notice';
import shared from '../shared/shared.module.css';
import { ConnectionForm, EnabledSwitch, fileTypesLabel, P, ProcessingForm, PromptForm } from './VisionForms';
import { useVisionSettings } from './useVisionSettings';

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Admin-only: OCR through a vision LLM, with Tesseract as the fallback. Applies without a restart. */
export default function VisionSection() {
  const { t } = useTranslation();
  const { values: v, isLoading, loadError, save } = useVisionSettings();

  if (isLoading) return <Skeleton lines={3} height={48} label={t('common.status.loading', 'Loading...')} />;
  if (!v) return <Notice tone="danger">{loadError ?? t(`${P}.messages.loadFailed`, 'Failed to load the vision model settings')}</Notice>;

  const types = fileTypesLabel(v.file_types);
  const connection = v.enabled
    ? t(`${P}.summary.on`, 'on · {{model}} at {{host}}', { model: v.model, host: hostOf(v.api_url) })
    : t(`${P}.summary.off`, 'off · Tesseract only');

  return (
    <div className={shared.stack}>
      <p className={formStyles.help}>
        {t(
          `${P}.intro`,
          'Transcribe PDFs and images with a vision language model behind an OpenAI-compatible API. Changes apply to the next document; no restart is needed.',
        )}
      </p>

      <SettingGroup id="vision-connection" title={t(`${P}.groups.connection`, 'Connection')} summary={connection}>
        <div className={formStyles.form}>
          <div className={formStyles.switches}>
            <EnabledSwitch values={v} onSave={save} />
          </div>
          <ConnectionForm values={v} onSave={save} />
        </div>
      </SettingGroup>

      <SettingGroup
        id="vision-processing"
        title={t(`${P}.groups.processing`, 'Processing')}
        summary={t(`${P}.summary.processing`, '{{types}} · {{timeout}}s per page · {{requests}} at once', {
          types: t(types.label, types.fallback).toLowerCase(),
          timeout: v.timeout_seconds,
          requests: v.max_concurrent_requests,
        })}
      >
        <ProcessingForm values={v} onSave={save} />
      </SettingGroup>

      <SettingGroup
        id="vision-prompt"
        title={t(`${P}.groups.prompt`, 'Prompt')}
        summary={v.prompt === null ? t(`${P}.summary.defaultPrompt`, 'built-in') : t(`${P}.summary.customPrompt`, 'custom')}
      >
        <PromptForm values={v} onSave={save} />
      </SettingGroup>
    </div>
  );
}
