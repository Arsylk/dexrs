# Rc: a record in d8's RecordTag shape, without accessors (so the records pass leaves it to
# the class-level fallback), whose canonical constructor (int b, String a) trims a before
# storing it: DEX order a, b; component order b, a (b from its store, a by its type).
.class public final Lt/Rc;
.super Lcom/android/tools/r8/RecordTag;
.source "Rc.java"

.field private final a:Ljava/lang/String;
.field private final b:I

.method public constructor <init>(ILjava/lang/String;)V
    .registers 4
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V
    iput p1, p0, Lt/Rc;->b:I
    invoke-virtual {p2}, Ljava/lang/String;->trim()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lt/Rc;->a:Ljava/lang/String;
    return-void
.end method
