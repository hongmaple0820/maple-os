export function WorkbenchScreen({ diffChunks = [], ptyQuickKeys = [], onSendKey }) {
  return {
    screen: "WorkbenchScreen",
    diffChunks,
    ptyQuickKeys,
    onSendKey,
  };
}
