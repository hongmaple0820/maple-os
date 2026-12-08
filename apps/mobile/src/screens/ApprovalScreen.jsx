export function ApprovalScreen({ ask, onDecide }) {
  return {
    screen: "ApprovalScreen",
    ask,
    requiresBiometricConfirm: Boolean(ask?.requiresBiometricConfirm),
    onDecide,
  };
}
