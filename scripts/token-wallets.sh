echo "ATA for" $MINT
echo "Wallet 1"
spl-token address --verbose --owner ~/test-wallet-1.json --token $MINT
echo "Wallet 2"
spl-token address --verbose --owner ~/test-wallet-2.json --token $MINT