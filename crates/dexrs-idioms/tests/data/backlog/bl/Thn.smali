.class public Lbl/Thn;
.super Lbl/NB;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0, p1}, Lbl/NB;-><init>(Ljava/lang/String;)V
    return-void
.end method

# R8 proved it never called: its body is throw null, its super(..) dropped.
.method private constructor <init>(I)V
    .registers 3
    const/4 v0, 0x0
    throw v0
.end method
