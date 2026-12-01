export interface AuthUser {
  id: string;
  username: string;
}

export interface AuthStatus {
  initialized: boolean;
  cookie_secure_mode: string;
  has_session_cookie?: boolean;
}

export interface AuthSessionResponse {
  access_token: string;
  user: AuthUser;
}

export interface AuthMeResponse {
  user: AuthUser;
  action_unlocked: boolean;
  action_unlock_expires_at: number | null;
}

export interface ActionUnlockResponse {
  action_token: string;
  expires_in_secs: number;
  expires_at: number;
}
