import { test, expect } from './fixtures/auth';
import type { Page } from '@playwright/test';
import { TIMEOUTS } from './utils/test-data';
import { TestHelpers } from './utils/test-helpers';
import { E2ETestAuthHelper, type E2ETestUser } from './utils/test-auth-helper';

/**
 * Failed OCR now lives in Intake → Needs attention (/intake?section=attention; the old
 * /documents/management URL redirects there). The documents are PDFs that are not really PDFs,
 * which the OCR pipeline always fails.
 *
 * The server retries a failed job by itself, about 5s apart, and refuses a manual retry until it
 * gives up. So one user's documents are seeded together and waited for once; each test that
 * retries has documents of its own.
 */
test.describe('OCR Retry Workflow', () => {
  const READ_ONLY = 'broken-a.pdf';
  const RETRY_LANGUAGES = 'broken-b.pdf';
  const RETRY_ONE_LANGUAGE = 'broken-i.pdf';
  const RETRY_DEFAULT = 'broken-h.pdf';
  const RETRY_BULK = ['broken-c.pdf', 'broken-d.pdf'];
  const SEEDED = [READ_ONLY, RETRY_LANGUAGES, RETRY_ONE_LANGUAGE, RETRY_DEFAULT, ...RETRY_BULK];

  let helpers: TestHelpers;
  let user: E2ETestUser;
  const ids = new Map<string, string>();

  test.beforeAll(async ({ browser }) => {
    test.setTimeout(TIMEOUTS.ocr + 30000);
    const page = await browser.newPage();
    const auth = new E2ETestAuthHelper(page);
    user = await auth.createTestUser();
    expect(await auth.loginUser(user.credentials)).toBe(true);

    const seeder = new TestHelpers(page);
    await Promise.all(
      SEEDED.map(async (name) => {
        const pdf = Buffer.from(`%PDF-1.4\nnot a real pdf ${name} ${Math.random()}\n`);
        ids.set(name, await seeder.uploadBufferViaAPI(name, pdf, 'application/pdf'));
      }),
    );
    await seeder.waitForAutoRetriesToEnd([...ids.values()], TIMEOUTS.ocr);
    await page.close();
  });

  test.use({ testUser: async ({}, use) => use(user) });

  const failedGrid = (page: Page) => page.getByRole('grid', { name: 'Failed documents' });
  const failedRow = (page: Page, name: string) => failedGrid(page).getByRole('row', { name: new RegExp(name.replace('.', '\\.')) });

  async function openAttention(page: Page) {
    await helpers.openIntake('attention');
    await expect(page.getByRole('tab', { name: /Needs attention/, selected: true })).toBeVisible();
  }

  /** Press Retry OCR in the document's open panel and return the server's answer. */
  async function pressRetry(page: Page, name: string) {
    const retry = page.waitForResponse(
      (r) => r.url().includes(`/api/documents/${ids.get(name)}/ocr/retry`) && r.request().method() === 'POST',
      { timeout: TIMEOUTS.medium },
    );
    await page.getByRole('dialog', { name }).getByRole('button', { name: 'Retry OCR' }).click();
    return retry;
  }

  test.beforeEach(async ({ dynamicUserPage }) => {
    helpers = new TestHelpers(dynamicUserPage);
  });

  // First, while every seeded document is still listed as failed.
  test('should display failed OCR documents', async ({ dynamicUserPage: page }) => {
    // The legacy management URL lands here
    await page.goto('/documents/management');
    await expect(page).toHaveURL(/\/intake\?section=attention/);
    await expect(page.getByRole('radio', { name: 'Failed OCR' })).toBeChecked();

    const row = failedRow(page, READ_ONLY);
    await expect(row).toBeVisible({ timeout: TIMEOUTS.medium });
    await expect(row).toContainText('Failed');
    // The tab carries the count
    await expect(page.getByRole('tab', { name: new RegExp(`Needs attention\\s*,\\s*${SEEDED.length}\\b`) })).toBeVisible();
  });

  test('should retry a failed OCR document with the chosen languages', async ({ dynamicUserPage: page }) => {
    await openAttention(page);
    await failedRow(page, RETRY_LANGUAGES).getByRole('rowheader').click();
    const panel = page.getByRole('dialog', { name: RETRY_LANGUAGES });
    await expect(panel).toBeVisible();

    const languages = panel.getByRole('region', { name: 'Retry with languages' });
    await languages.getByRole('button', { name: /Select OCR languages/ }).click();
    for (const language of ['Spanish', 'French']) {
      await languages.getByRole('group', { name: 'Available Languages' }).getByText(language, { exact: true }).click();
    }

    const response = await pressRetry(page, RETRY_LANGUAGES);
    expect(response.ok()).toBe(true);
    expect(response.request().postDataJSON().languages).toEqual(['spa', 'fra']);
    await helpers.waitForToast(/OCR retry queued/);
  });

  test('should retry failed OCR with different language', async ({ dynamicUserPage: page }) => {
    await openAttention(page);
    await failedRow(page, RETRY_ONE_LANGUAGE).getByRole('rowheader').click();
    const languages = page.getByRole('dialog', { name: RETRY_ONE_LANGUAGE }).getByRole('region', { name: 'Retry with languages' });
    await languages.getByRole('button', { name: /Select OCR languages/ }).click();
    await languages.getByRole('group', { name: 'Available Languages' }).getByText('Spanish', { exact: true }).click();

    const response = await pressRetry(page, RETRY_ONE_LANGUAGE);
    expect(response.ok()).toBe(true);
    expect(response.request().postDataJSON().languages).toEqual(['spa']);
    await helpers.waitForToast(/OCR retry queued/);
  });

  test('should retry a failed OCR document with the default language', async ({ dynamicUserPage: page }) => {
    await openAttention(page);
    await failedRow(page, RETRY_DEFAULT).getByRole('rowheader').click();
    await expect(page.getByRole('dialog', { name: RETRY_DEFAULT })).toBeVisible();

    // No languages picked: the request still carries a JSON body (it used to be empty, which
    // the server refused with 415).
    const response = await pressRetry(page, RETRY_DEFAULT);
    expect(response.status()).not.toBe(415);
    expect(response.request().headers()['content-type']).toMatch(/^application\/json/);
    expect(response.request().postDataJSON()).toEqual({});
    expect(response.ok()).toBe(true);
    await helpers.waitForToast(/OCR retry queued/);
  });

  test('should bulk retry multiple failed OCR documents', async ({ dynamicUserPage: page }) => {
    await openAttention(page);

    for (const name of RETRY_BULK) {
      await failedRow(page, name).getByRole('checkbox').check({ force: true });
    }

    await page.getByRole('button', { name: 'Retry…' }).click();
    const modal = page.getByRole('dialog', { name: 'Bulk OCR retry' });
    await expect(modal).toBeVisible();
    await expect(modal.getByText(/Retry selected documents \(2 selected\)/)).toBeVisible();

    await modal.getByRole('button', { name: 'Preview' }).click();
    const execute = modal.getByRole('button', { name: /^Retry \d+ documents$/ });
    await expect(execute).toBeEnabled({ timeout: TIMEOUTS.medium });
    const bulk = helpers.waitForApiCall('/api/documents/ocr/retry/bulk', TIMEOUTS.long);
    await execute.click();
    expect((await bulk).ok()).toBe(true);
  });

  test('should show OCR retry history', async ({ dynamicUserPage: page }) => {
    await openAttention(page);

    await failedRow(page, READ_ONLY).getByRole('rowheader').click();
    const panel = page.getByRole('dialog', { name: READ_ONLY });
    const history = panel.getByRole('region', { name: 'OCR retry history' });
    await expect(history).toBeVisible();
    await expect(history.getByRole('button', { name: 'Refresh' })).toBeVisible();
  });

  test('should display OCR failure reasons', async ({ dynamicUserPage: page }) => {
    await openAttention(page);

    const row = failedRow(page, READ_ONLY);
    await expect(row.getByRole('gridcell').nth(2)).not.toBeEmpty();

    await row.getByRole('rowheader').click();
    const panel = page.getByRole('dialog', { name: READ_ONLY });
    await expect(panel.getByRole('group', { name: 'Failure' }).getByRole('term').filter({ hasText: 'Reason' })).toBeVisible();
    const message = panel.getByRole('region', { name: 'Error message' });
    await expect(message).toBeVisible();
    await expect(message).not.toBeEmpty();
    await expect(panel.getByRole('region', { name: 'Retry recommendations' })).toBeVisible();
  });

  test('should filter failed documents by failure type', async ({ dynamicUserPage: page }) => {
    await openAttention(page);
    await expect(failedRow(page, READ_ONLY)).toBeVisible();

    // Low-confidence documents are a separate view with their own threshold
    const show = page.getByRole('radiogroup', { name: 'Show' });
    await show.getByText('Low confidence', { exact: true }).click();
    await expect(page).toHaveURL(/view=/);
    await expect(failedGrid(page)).toHaveCount(0);
    await expect(page.getByRole('slider').first()).toBeVisible();

    await show.getByText('Failed OCR', { exact: true }).click();
    await expect(failedRow(page, READ_ONLY)).toBeVisible();
  });
});
