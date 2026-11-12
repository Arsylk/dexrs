# Debug-info names the printer does not take (docs/PLUGINS.md section 4.3): a local whose
# name is no Java identifier. With the smart-naming plugin it is named from its defining call
# (Intent.getStringExtra("user_id") gives userId); without it, from its type (str).
.class public Lfx/smali/naming/Names;
.super Ljava/lang/Object;
.source "Names.java"

.method public constructor <init>()V
    .registers 1
    .prologue
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static read(Landroid/content/Intent;)Ljava/lang/String;
    .registers 3
    .param p0, "intent"    # Landroid/content/Intent;
    .prologue
    .line 10
    const-string v0, "user_id"
    invoke-virtual {p0, v0}, Landroid/content/Intent;->getStringExtra(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    .local v0, "user-id":Ljava/lang/String;
    .line 11
    invoke-virtual {v0, v0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    .line 12
    return-object v1
.end method

# A local named like a keyword: its type gives the name (an AtomicInteger is a counter).
.method public static count(I)I
    .registers 3
    .param p0, "n"    # I
    .prologue
    .line 20
    new-instance v0, Ljava/util/concurrent/atomic/AtomicInteger;
    invoke-direct {v0, p0}, Ljava/util/concurrent/atomic/AtomicInteger;-><init>(I)V
    .local v0, "class":Ljava/util/concurrent/atomic/AtomicInteger;
    .line 21
    invoke-virtual {v0}, Ljava/util/concurrent/atomic/AtomicInteger;->incrementAndGet()I
    invoke-virtual {v0}, Ljava/util/concurrent/atomic/AtomicInteger;->get()I
    move-result v1
    .line 22
    return v1
.end method
