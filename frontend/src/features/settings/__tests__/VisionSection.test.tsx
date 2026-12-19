import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import VisionSection from '../vision/VisionSection';
import { apiMock, httpError, ok, renderSettings } from './settingsTestUtils';

vi.mock('../../../services/api', async (importOriginal) => (await import('./apiMock')).mockApiModule(importOriginal));

const DEFAULT_PROMPT = 'Transcribe all of the text.';

const SAVED = {
  enabled: true,
  api_url: 'http://ollama:11434/v1',
  model: 'qwen2.5vl:7b',
  api_key_set: true,
  timeout_seconds: 120,
  max_concurrent_requests: 2,
  file_types: 'all',
  prompt: null,
  default_prompt: DEFAULT_PROMPT,
};

async function openGroup(user: ReturnType<typeof userEvent.setup>, name: string) {
  await user.click(await screen.findByRole('button', { name: `Edit ${name}` }));
  return screen.getByRole('region', { name });
}

const lastPut = () => apiMock.put.mock.calls.at(-1) as [string, Record<string, unknown>];

beforeEach(() => {
  apiMock.get.mockResolvedValue(ok(SAVED));
  apiMock.put.mockImplementation(async (_url: string, body: Record<string, unknown>) =>
    ok({ ...SAVED, ...body, api_key_set: body.api_key === '' ? false : SAVED.api_key_set, default_prompt: DEFAULT_PROMPT }),
  );
});

describe('VisionSection', () => {
  it('summarises each group in one line', async () => {
    renderSettings(<VisionSection />);
    expect(await screen.findByText('on · qwen2.5vl:7b at ollama:11434')).toBeInTheDocument();
    expect(screen.getByText('images and pdfs · 120s per page · 2 at once')).toBeInTheDocument();
    expect(screen.getByText('built-in')).toBeInTheDocument();
    expect(apiMock.get).toHaveBeenCalledWith('/settings/vision');
  });

  it('turns the model off immediately with the full settings and no key', async () => {
    const user = userEvent.setup();
    renderSettings(<VisionSection />);
    const region = await openGroup(user, 'Connection');
    await user.click(screen.getByRole('switch', { name: /Use the vision model for OCR/ }));
    await waitFor(() => expect(apiMock.put).toHaveBeenCalled());
    const [url, body] = lastPut();
    expect(url).toBe('/settings/vision');
    expect(body).toMatchObject({ enabled: false, api_url: SAVED.api_url, model: SAVED.model, file_types: 'all' });
    expect(body).not.toHaveProperty('api_key');
    expect(region).toBeInTheDocument();
    expect(await screen.findByText('off · Tesseract only')).toBeInTheDocument();
  });

  it('never shows the stored key and sends a new one only when typed', async () => {
    const user = userEvent.setup();
    renderSettings(<VisionSection />);
    await openGroup(user, 'Connection');
    const key = screen.getByLabelText('API key');
    expect(key).toHaveValue('');
    expect(key).toHaveAttribute('type', 'password');
    expect(screen.getByText('A key is stored. Leave this empty to keep it.')).toBeInTheDocument();

    const model = screen.getByLabelText('Model');
    await user.clear(model);
    await user.type(model, 'llava');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(apiMock.put).toHaveBeenCalledTimes(1));
    expect(lastPut()[1]).toMatchObject({ model: 'llava' });
    expect(lastPut()[1]).not.toHaveProperty('api_key');

    await user.type(screen.getByLabelText('API key'), 'sk-new');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(apiMock.put).toHaveBeenCalledTimes(2));
    expect(lastPut()[1]).toMatchObject({ api_key: 'sk-new' });
  });

  it('does not treat a whitespace-only key as a change', async () => {
    const user = userEvent.setup();
    renderSettings(<VisionSection />);
    await openGroup(user, 'Connection');
    await user.type(screen.getByLabelText('API key'), '   ');
    expect(screen.queryByRole('button', { name: 'Save' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Remove stored key' })).toBeInTheDocument();
  });

  it('runs overlapping saves in order so the later one keeps the earlier change', async () => {
    const user = userEvent.setup();
    let release: () => void = () => undefined;
    apiMock.put.mockImplementationOnce(
      (_url: string, body: Record<string, unknown>) =>
        new Promise((resolve) => {
          release = () => resolve(ok({ ...SAVED, ...body, default_prompt: DEFAULT_PROMPT }));
        }),
    );
    renderSettings(<VisionSection />);
    await openGroup(user, 'Connection');
    const model = screen.getByLabelText('Model');
    await user.clear(model);
    await user.type(model, 'llava');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(apiMock.put).toHaveBeenCalledTimes(1));

    // Turned off while the model save is still in flight: it waits its turn.
    await user.click(screen.getByRole('switch', { name: /Use the vision model for OCR/ }));
    expect(apiMock.put).toHaveBeenCalledTimes(1);

    release();
    await waitFor(() => expect(apiMock.put).toHaveBeenCalledTimes(2));
    expect(lastPut()[1]).toMatchObject({ enabled: false, model: 'llava' });
  });

  it('removes the stored key', async () => {
    const user = userEvent.setup();
    renderSettings(<VisionSection />);
    await openGroup(user, 'Connection');
    await user.click(screen.getByRole('button', { name: 'Remove stored key' }));
    await waitFor(() => expect(lastPut()[1]).toMatchObject({ api_key: '' }));
    expect(await screen.findByText('Leave empty if the API needs no key.')).toBeInTheDocument();
  });

  it('shows the server message inline when a save is refused', async () => {
    const user = userEvent.setup();
    apiMock.put.mockRejectedValueOnce(
      httpError(400, { error: 'Re-enter the API key when changing the API URL', code: 'BAD_REQUEST', status: 400 }),
    );
    renderSettings(<VisionSection />);
    await openGroup(user, 'Connection');
    const url = screen.getByLabelText('API URL');
    await user.clear(url);
    await user.type(url, 'https://openrouter.ai/api/v1');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect((await screen.findAllByText('Re-enter the API key when changing the API URL')).length).toBeGreaterThan(0);
  });

  it('validates processing limits before saving', async () => {
    const user = userEvent.setup();
    renderSettings(<VisionSection />);
    await openGroup(user, 'Processing');
    const timeout = screen.getByLabelText('Timeout per page (seconds)');
    await user.clear(timeout);
    await user.type(timeout, '0');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Enter a value from 1 to 3600.')).toBeInTheDocument();
    expect(apiMock.put).not.toHaveBeenCalled();

    await user.clear(timeout);
    await user.type(timeout, '45');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(lastPut()[1]).toMatchObject({ timeout_seconds: 45, max_concurrent_requests: 2 }));
  });

  it('saves a custom prompt and can go back to the built-in one', async () => {
    const user = userEvent.setup();
    renderSettings(<VisionSection />);
    await openGroup(user, 'Prompt');
    const prompt = screen.getByRole('textbox', { name: 'Prompt' });
    expect(prompt).toHaveValue(DEFAULT_PROMPT);
    await user.clear(prompt);
    await user.type(prompt, 'Only the handwriting.');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(lastPut()[1]).toMatchObject({ prompt: 'Only the handwriting.' }));
    expect(await screen.findByText('custom')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Use built-in prompt' }));
    await waitFor(() => expect(lastPut()[1]).toMatchObject({ prompt: null }));
  });
});
