# Resolution (DEOBF 8.1): a public class with public, protected and private members.
.class public Lr/Base;
.super Ljava/lang/Object;

.field public static PF:I
.field public pubInst:I
.field private priv:I
.field protected prot:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method private constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public m()V
    .registers 1
    return-void
.end method

.method public n(I)Ljava/lang/Object;
    .registers 2
    const/4 v0, 0x0
    return-object v0
.end method

.method private hidden()V
    .registers 1
    return-void
.end method

.method protected pro(J)V
    .registers 3
    return-void
.end method
