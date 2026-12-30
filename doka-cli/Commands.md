Only for admin user, we generate a token with the cek, it will allow the folllowing commands

doka-cli token generate

The key is the secret DOKA_CEK of ~/.doka-secrets. Use "-c <file>" for a file that holds only the key.

Then we can create an admin customer

doka-cli customer create -n "DENIS_CUST" -e "denis.2@inc.com" -ap "Myadmin123;"
