export function issue(accessToken: string, userId: string) {
  logger.info(`issued ${accessToken} for ${userId}`);
}
