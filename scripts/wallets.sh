
# create mint keypair
solana-keygen new -o ~/mint-keypair.json --no-bip39-passphrase

solana-keygen new -o ~/test-wallet-1.json
solana config set --url localhost
solana airdrop 100 ~/test-wallet-1.json
solana balance

solana-keygen new -o ~/test-wallet-2.json
solana airdrop 100 ~/test-wallet-2.json
solana balance
