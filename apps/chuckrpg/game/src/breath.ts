/** Lets the page draw and hear what is pressed before more is worked out. */
export const breath = (): Promise<void> => new Promise((go) => setTimeout(go));
