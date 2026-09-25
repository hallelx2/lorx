// Typed calls for the account's tokens and SSH keys, for the browser client (api()) and the
// server one (createServerLorxClient()) alike.
//
// Why this exists: lorx-server's OpenAPI document reuses operationIds (`list`, `create`,
// `delete`, `update`) across handlers, and openapi-typescript keys `operations` by operationId,
// so in @lorx/api `GET /user/tokens` is typed as the change request list, `POST /user/tokens` as
// creating a repository, and so on (HAL-1586). Until the server gives each operation its own
// id, these calls state the real shapes from components["schemas"], which are correct. Delete
// this file and call the client directly once HAL-1586 lands.
import type { components } from "@lorx/api";

type S = components["schemas"];

/** What openapi-fetch answers: `data` on success, `error` (an ErrorBody) otherwise. */
export type Answer<T> = { data?: T; error?: unknown; response: Response };

type Init = { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; body?: unknown; headers?: Record<string, string> };
type Loose = {
  GET(path: string, init?: Init): Promise<Answer<unknown>>;
  POST(path: string, init?: Init): Promise<Answer<unknown>>;
  PATCH(path: string, init?: Init): Promise<Answer<unknown>>;
  DELETE(path: string, init?: Init): Promise<Answer<unknown>>;
};

/** Any openapi-fetch client for the Lorx API. */
export function accountApi(client: unknown) {
  const c = client as Loose;
  const as = <T>(p: Promise<Answer<unknown>>) => p as Promise<Answer<T>>;
  const id = (v: string) => ({ path: { id: v } });
  return {
    tokens: () => as<S["TokenList"]>(c.GET("/api/v1/user/tokens")),
    createToken: (body: S["NewTokenRequest"], headers?: Record<string, string>) => as<S["CreatedToken"]>(c.POST("/api/v1/user/tokens", { body, headers })),
    renewToken: (tokenId: string, headers?: Record<string, string>) => as<S["TokenOut"]>(c.POST("/api/v1/user/tokens/{id}/renew", { params: id(tokenId), headers })),
    deleteToken: (tokenId: string) => as<undefined>(c.DELETE("/api/v1/user/tokens/{id}", { params: id(tokenId) })),
    keys: () => as<S["KeyList"]>(c.GET("/api/v1/user/keys")),
    addKey: (body: S["NewKeyRequest"], headers?: Record<string, string>) => as<S["KeyOut"]>(c.POST("/api/v1/user/keys", { body, headers })),
    updateKey: (keyId: string, body: S["UpdateKeyRequest"], headers?: Record<string, string>) =>
      as<S["KeyOut"]>(c.PATCH("/api/v1/user/keys/{id}", { params: id(keyId), body, headers })),
    deleteKey: (keyId: string) => as<undefined>(c.DELETE("/api/v1/user/keys/{id}", { params: id(keyId) })),
  };
}
