.class public final Lop/Sbox;
.super Ljava/lang/Object;
.source "Sbox.java"


# static fields
.field static final INSTANCE:Lop/Sbox;


# instance fields
.field final t:[[I


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 9
    new-instance v0, Lop/Sbox;

    const/4 v1, 0x2

    new-array v1, v1, [I

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lop/Sbox;-><init>([IZ)V

    sput-object v0, Lop/Sbox;->INSTANCE:Lop/Sbox;

    return-void
.end method

.method constructor <init>([IZ)V
    .registers 8
    .param p1, "key"    # [I
    .param p2, "schedule"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "key",
            "schedule"
        }
    .end annotation

    .line 13
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 14
    const/4 v0, 0x2

    new-array v0, v0, [[I

    const/16 v1, 0xd

    const/16 v2, 0x11

    const/4 v3, 0x7

    const/16 v4, 0xb

    filled-new-array {v3, v4, v1, v2}, [I

    move-result-object v1

    const/4 v2, 0x0

    aput-object v1, v0, v2

    const/16 v1, 0x1d

    const/16 v2, 0x1f

    const/16 v3, 0x13

    const/16 v4, 0x17

    filled-new-array {v3, v4, v1, v2}, [I

    move-result-object v1

    const/4 v2, 0x1

    aput-object v1, v0, v2

    iput-object v0, p0, Lop/Sbox;->t:[[I

    .line 15
    if-eqz p2, :cond_0

    .line 16
    invoke-direct {p0, p1}, Lop/Sbox;->mix([I)V

    .line 18
    :cond_0
    return-void
.end method

.method static f(I)I
    .registers 4
    .param p0, "x"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 27
    sget-object v0, Lop/Sbox;->INSTANCE:Lop/Sbox;

    iget-object v0, v0, Lop/Sbox;->t:[[I

    const/4 v1, 0x0

    aget-object v0, v0, v1

    and-int/lit8 v1, p0, 0x3

    aget v0, v0, v1

    sget-object v1, Lop/Sbox;->INSTANCE:Lop/Sbox;

    iget-object v1, v1, Lop/Sbox;->t:[[I

    const/4 v2, 0x1

    aget-object v1, v1, v2

    ushr-int/lit8 v2, p0, 0x2

    and-int/lit8 v2, v2, 0x3

    aget v1, v1, v2

    add-int/2addr v0, v1

    return v0
.end method

.method private mix([I)V
    .registers 6
    .param p1, "key"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "key"
        }
    .end annotation

    .line 21
    const/4 v0, 0x0

    .local v0, "i":I
    :goto_0
    iget-object v1, p0, Lop/Sbox;->t:[[I

    const/4 v2, 0x0

    aget-object v1, v1, v2

    array-length v1, v1

    if-ge v0, v1, :cond_0

    .line 22
    iget-object v1, p0, Lop/Sbox;->t:[[I

    aget-object v1, v1, v2

    aget v3, v1, v0

    aget v2, p1, v2

    xor-int/2addr v2, v3

    aput v2, v1, v0

    .line 21
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 24
    .end local v0    # "i":I
    :cond_0
    return-void
.end method
