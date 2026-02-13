# Create a token and move it around
MINT=$(solana-keygen pubkey ~/mint-keypair.json)
spl-token create-token ~/mint-keypair.json
spl-token create-account $MINT
spl-token mint $MINT 1000
spl-token transfer $MINT 66 ~/test-wallet-1.json --fund-recipient --allow-unfunded-recipient
spl-token transfer $MINT 33 ~/test-wallet-2.json --fund-recipient --allow-unfunded-recipient

echo "Mint address: $MINT"
