import { useState, type FormEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { Key } from 'react-aria-components';
import type { VisionOcrSettingsResponse } from '../../../types/generated';
import { Button, Select, SelectItem, Switch, TextField } from '../../../ui';
import { Notice } from '../shared/Notice';
import formStyles from '../form/form.module.css';
import type { VisionPatch } from './useVisionSettings';

export const P = 'settings.vision';
export const MAX_TIMEOUT_SECONDS = 3600;
export const MAX_CONCURRENT_REQUESTS = 32;

interface FormProps {
  values: VisionOcrSettingsResponse;
  onSave: (patch: VisionPatch) => Promise<void>;
}

/** Shared Save/Cancel footer and error line for a draft-based form. */
function DraftForm({
  dirty,
  saving,
  error,
  onCancel,
  onSubmit,
  children,
}: {
  dirty: boolean;
  saving: boolean;
  error: string | null;
  onCancel: () => void;
  onSubmit: () => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <form
      className={formStyles.form}
      noValidate
      onSubmit={(e: FormEvent) => {
        e.preventDefault();
        onSubmit();
      }}
    >
      {children}
      {error ? <Notice tone="danger">{error}</Notice> : null}
      {dirty ? (
        <div className={formStyles.actions}>
          <Button variant="ghost" onPress={onCancel} isDisabled={saving}>
            {t('common.actions.cancel')}
          </Button>
          <Button variant="primary" type="submit" isPending={saving}>
            {t('common.actions.save')}
          </Button>
        </div>
      ) : null}
    </form>
  );
}

/** Runs `onSave` with pending state and keeps the server's message for inline display. */
function useSubmit(onSave: (patch: VisionPatch) => Promise<void>) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (patch: VisionPatch, onDone: () => void) => {
    setSaving(true);
    setError(null);
    try {
      await onSave(patch);
      onDone();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };
  return { saving, error, setError, submit };
}

/** On/off switch that saves immediately and falls back to the saved value on failure. */
export function EnabledSwitch({ values, onSave }: FormProps) {
  const { t } = useTranslation();
  const [pending, setPending] = useState<boolean | null>(null);
  return (
    <Switch
      label={t(`${P}.enabled`, 'Use the vision model for OCR')}
      description={t(
        `${P}.enabledHelp`,
        'Documents are transcribed by the model first. Tesseract is used when the model fails or times out.',
      )}
      isSelected={pending ?? values.enabled}
      isDisabled={pending !== null}
      onChange={async (next) => {
        setPending(next);
        try {
          await onSave({ enabled: next });
        } catch {
          /* the save already toasted the error */
        } finally {
          setPending(null);
        }
      }}
    />
  );
}

/** API URL, model and the write-only API key. */
export function ConnectionForm({ values, onSave }: FormProps) {
  const { t } = useTranslation();
  const [apiUrl, setApiUrl] = useState<string | null>(null);
  const [model, setModel] = useState<string | null>(null);
  const [apiKey, setApiKey] = useState('');
  const { saving, error, setError, submit } = useSubmit(onSave);

  const url = apiUrl ?? values.api_url;
  const name = model ?? values.model;
  const dirty = url !== values.api_url || name !== values.model || apiKey.trim() !== '';
  const reset = () => {
    setApiUrl(null);
    setModel(null);
    setApiKey('');
    setError(null);
  };

  return (
    <DraftForm
      dirty={dirty}
      saving={saving}
      error={error}
      onCancel={reset}
      onSubmit={() =>
        void submit({ api_url: url.trim(), model: name.trim(), ...(apiKey.trim() ? { api_key: apiKey.trim() } : {}) }, reset)
      }
    >
      <div className={formStyles.fields}>
        <TextField
          label={t(`${P}.apiUrl`, 'API URL')}
          description={t(`${P}.apiUrlHelp`, 'Base URL of an OpenAI-compatible API, such as Ollama, vLLM or OpenRouter.')}
          placeholder="http://ollama:11434/v1"
          type="url"
          value={url}
          onChange={setApiUrl}
          isDisabled={saving}
        />
        <TextField
          label={t(`${P}.model`, 'Model')}
          description={t(`${P}.modelHelp`, 'A model that accepts images.')}
          placeholder="qwen2.5vl:7b"
          value={name}
          onChange={setModel}
          isDisabled={saving}
        />
        <TextField
          label={t(`${P}.apiKey`, 'API key')}
          description={
            values.api_key_set
              ? t(`${P}.apiKeyStored`, 'A key is stored. Leave this empty to keep it.')
              : t(`${P}.apiKeyHelp`, 'Leave empty if the API needs no key.')
          }
          type="password"
          autoComplete="new-password"
          value={apiKey}
          onChange={setApiKey}
          isDisabled={saving}
        />
      </div>
      {values.api_key_set && !dirty ? (
        <div>
          <Button variant="ghost" onPress={() => void submit({ api_key: '' }, reset)} isPending={saving}>
            {t(`${P}.removeKey`, 'Remove stored key')}
          </Button>
        </div>
      ) : null}
    </DraftForm>
  );
}

const FILE_TYPES = [
  { value: 'all', label: `${P}.fileTypesAll`, fallback: 'Images and PDFs' },
  { value: 'images', label: `${P}.fileTypesImages`, fallback: 'Images only' },
];

export function fileTypesLabel(value: string): { label: string; fallback: string } {
  return FILE_TYPES.find((o) => o.value === value) ?? FILE_TYPES[0];
}

function rangeError(raw: string, max: number, t: ReturnType<typeof useTranslation>['t']): string | null {
  const n = Number(raw.trim());
  if (raw.trim() === '' || !Number.isInteger(n) || n < 1 || n > max) {
    return t('settings.validation.range', 'Enter a value from {{min}} to {{max}}.', { min: 1, max });
  }
  return null;
}

/** Which files go to the model, the per-page timeout and the request limit. */
export function ProcessingForm({ values, onSave }: FormProps) {
  const { t } = useTranslation();
  const [fileTypes, setFileTypes] = useState<string | null>(null);
  const [timeout, setTimeoutValue] = useState<string | null>(null);
  const [concurrent, setConcurrent] = useState<string | null>(null);
  const [checked, setChecked] = useState(false);
  const { saving, error, setError, submit } = useSubmit(onSave);

  const types = fileTypes ?? values.file_types;
  const timeoutRaw = timeout ?? String(values.timeout_seconds);
  const concurrentRaw = concurrent ?? String(values.max_concurrent_requests);
  const timeoutError = checked ? rangeError(timeoutRaw, MAX_TIMEOUT_SECONDS, t) : null;
  const concurrentError = checked ? rangeError(concurrentRaw, MAX_CONCURRENT_REQUESTS, t) : null;
  const dirty =
    types !== values.file_types ||
    timeoutRaw !== String(values.timeout_seconds) ||
    concurrentRaw !== String(values.max_concurrent_requests);
  const reset = () => {
    setFileTypes(null);
    setTimeoutValue(null);
    setConcurrent(null);
    setChecked(false);
    setError(null);
  };

  return (
    <DraftForm
      dirty={dirty}
      saving={saving}
      error={error}
      onCancel={reset}
      onSubmit={() => {
        setChecked(true);
        if (rangeError(timeoutRaw, MAX_TIMEOUT_SECONDS, t) || rangeError(concurrentRaw, MAX_CONCURRENT_REQUESTS, t)) return;
        void submit(
          { file_types: types, timeout_seconds: Number(timeoutRaw), max_concurrent_requests: Number(concurrentRaw) },
          reset,
        );
      }}
    >
      <div className={formStyles.fields}>
        <Select
          label={t(`${P}.fileTypes`, 'Files sent to the model')}
          description={t(`${P}.fileTypesHelp`, 'Other files use the standard OCR pipeline.')}
          selectedKey={types}
          onSelectionChange={(k: Key | null) => k !== null && setFileTypes(String(k))}
          isDisabled={saving}
        >
          {FILE_TYPES.map((o) => (
            <SelectItem key={o.value} id={o.value} textValue={t(o.label, o.fallback)}>
              {t(o.label, o.fallback)}
            </SelectItem>
          ))}
        </Select>
        <TextField
          label={t(`${P}.timeout`, 'Timeout per page (seconds)')}
          description={t(`${P}.timeoutHelp`, 'Tesseract takes over when a page takes longer.')}
          type="number"
          inputMode="numeric"
          value={timeoutRaw}
          onChange={setTimeoutValue}
          isDisabled={saving}
          isInvalid={Boolean(timeoutError)}
          errorMessage={timeoutError ?? undefined}
          validationBehavior="aria"
        />
        <TextField
          label={t(`${P}.concurrent`, 'Concurrent requests')}
          description={t(`${P}.concurrentHelp`, 'Requests sent at once across all OCR jobs. Match what the server can run in parallel.')}
          type="number"
          inputMode="numeric"
          value={concurrentRaw}
          onChange={setConcurrent}
          isDisabled={saving}
          isInvalid={Boolean(concurrentError)}
          errorMessage={concurrentError ?? undefined}
          validationBehavior="aria"
        />
      </div>
    </DraftForm>
  );
}

/** The transcription prompt; empty means the built-in one. */
export function PromptForm({ values, onSave }: FormProps) {
  const { t } = useTranslation();
  const [prompt, setPrompt] = useState<string | null>(null);
  const { saving, error, setError, submit } = useSubmit(onSave);

  const saved = values.prompt ?? values.default_prompt;
  const text = prompt ?? saved;
  const dirty = text !== saved;
  const reset = () => {
    setPrompt(null);
    setError(null);
  };
  const custom = text.trim() !== '' && text.trim() !== values.default_prompt;

  return (
    <DraftForm
      dirty={dirty}
      saving={saving}
      error={error}
      onCancel={reset}
      onSubmit={() => void submit({ prompt: custom ? text.trim() : null }, reset)}
    >
      <TextField
        label={t(`${P}.prompt`, 'Prompt')}
        description={t(`${P}.promptHelp`, 'Sent with every page. Leave it empty to use the built-in prompt.')}
        multiline
        rows={6}
        value={text}
        onChange={setPrompt}
        isDisabled={saving}
      />
      {values.prompt !== null && !dirty ? (
        <div>
          <Button variant="ghost" onPress={() => void submit({ prompt: null }, reset)} isPending={saving}>
            {t(`${P}.useDefaultPrompt`, 'Use built-in prompt')}
          </Button>
        </div>
      ) : null}
    </DraftForm>
  );
}
