import { describe, test, expect, vi, beforeEach, afterEach } from 'vitest';
import { screen, act } from '@testing-library/react';
import { NotificationProvider, useNotifications } from '../NotificationContext';
import { renderWithProviders } from '../../test/test-utils';
import React from 'react';

// Simple test component
const SimpleTestComponent: React.FC = () => {
  const {
    notifications,
    unreadCount,
    addNotification,
    markAsRead,
    clearNotification,
  } = useNotifications();

  return (
    <div>
      <div data-testid="unread-count">{unreadCount}</div>
      <div data-testid="notifications-count">{notifications.length}</div>
      <button
        data-testid="add-notification"
        onClick={() =>
          addNotification({
            type: 'success',
            title: 'Test',
            message: 'Test message',
          })
        }
      >
        Add Notification
      </button>
      {notifications.map((notification) => (
        <div key={notification.id} data-testid={`notification-${notification.id}`}>
          <span data-testid={`title-${notification.id}`}>{notification.title}</span>
          <span data-testid={`read-${notification.id}`}>{notification.read.toString()}</span>
          <button
            data-testid={`mark-read-${notification.id}`}
            onClick={() => markAsRead(notification.id)}
          >
            Mark Read
          </button>
          <button
            data-testid={`clear-${notification.id}`}
            onClick={() => clearNotification(notification.id)}
          >
            Clear
          </button>
        </div>
      ))}
    </div>
  );
};

const renderWithProvider = () => {
  return renderWithProviders(
    <NotificationProvider>
      <SimpleTestComponent />
    </NotificationProvider>
  );
};

describe('NotificationContext - Simple Tests', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  test('should mark notification as read', () => {
    renderWithProvider();
    
    // Add notification
    act(() => {
      screen.getByTestId('add-notification').click();
    });

    expect(screen.getByTestId('unread-count')).toHaveTextContent('1');

    // Mark as read
    act(() => {
      const markReadButton = screen.getByRole('button', { name: /mark read/i });
      markReadButton.click();
    });

    expect(screen.getByTestId('unread-count')).toHaveTextContent('0');
    expect(screen.getByTestId('notifications-count')).toHaveTextContent('1');
    expect(screen.getByText('true')).toBeInTheDocument(); // Should be marked as read
  });

  test('should handle multiple notifications', () => {
    renderWithProvider();
    
    // Add multiple notifications
    act(() => {
      screen.getByTestId('add-notification').click();
      screen.getByTestId('add-notification').click();
      screen.getByTestId('add-notification').click();
    });

    expect(screen.getByTestId('notifications-count')).toHaveTextContent('3');
    expect(screen.getByTestId('unread-count')).toHaveTextContent('3');
  });
});
