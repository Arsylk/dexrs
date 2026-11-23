.class public abstract Lx0;
.super Ld;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"

# interfaces
.implements Le0;


# instance fields
.field public final d:B


# direct methods
.method public constructor <init>(ILc;)V
    .registers 3

    .line 1
    invoke-direct {p0, p2}, Ld;-><init>(Lc;)V

    .line 2
    .line 3
    .line 4
    iput-byte p1, p0, Lx0;->d:B

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a()I
    .registers 1

    .line 1
    iget-byte p0, p0, Lx0;->d:B

    .line 2
    .line 3
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 2

    .line 1
    iget-object v0, p0, La;->a:Lc;

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    invoke-static {p0}, Ll0;->a(Le0;)Ljava/lang/String;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    return-object p0

    .line 10
    :cond_0
    invoke-super {p0}, La;->toString()Ljava/lang/String;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    return-object p0
.end method
