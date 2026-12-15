import { defineConfig, devices } from './console/node_modules/@playwright/test';

const baseURL = process.env.PLAYWRIGHT_BASE_URL || 'http://127.0.0.1:5329';

export default defineConfig({
  projects: [
    {
      name: 'fullstack',
      use: { ...devices['Desktop Chrome'], locale: 'en-US' },
    },
  ],
  reporter: 'list',
  testDir: './e2e',
  use: {
    baseURL,
    locale: 'en-US',
    screenshot: 'only-on-failure',
    trace: 'on-first-retry',
  },
  webServer: process.env.PLAYWRIGHT_BASE_URL
    ? undefined
    : {
        command:
          'pnpm --dir console --filter @operon/workbench exec vite --mode development --port 5329 --strictPort',
        reuseExistingServer: !process.env.CI,
        timeout: 60_000,
        url: baseURL,
      },
  workers: 1,
});
