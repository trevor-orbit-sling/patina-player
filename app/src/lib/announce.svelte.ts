/** Things a sighted user sees happen and a screen reader user must be told: "3 tracks added to the queue". */
class Announcer {
  message = $state('');
  say(text: string) {
    // The same sentence twice in a row must still be read: clear first, then set on the next frame.
    this.message = '';
    requestAnimationFrame(() => (this.message = text));
  }
}
export const announcer = new Announcer();
