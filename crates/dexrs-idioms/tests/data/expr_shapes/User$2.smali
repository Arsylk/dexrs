# Part of expr_shapes.dex: a second switch map class of the same shape as User$1, whose
# array User.tamper() writes into (so the switches through it are left alone).

.class synthetic Lx/User$2;
.super Ljava/lang/Object;
.source "User.java"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lx/User;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x1008
    name = null
.end annotation

.field static final synthetic $SwitchMap$x$E:[I

.method static constructor <clinit>()V
    .registers 3
    invoke-static {}, Lx/E;->values()[Lx/E;
    move-result-object v0
    array-length v0, v0
    new-array v0, v0, [I
    sput-object v0, Lx/User$2;->$SwitchMap$x$E:[I

    :try_start_0
    sget-object v0, Lx/User$2;->$SwitchMap$x$E:[I
    sget-object v1, Lx/E;->A:Lx/E;
    invoke-virtual {v1}, Lx/E;->ordinal()I
    move-result v1
    const/4 v2, 0x1
    aput v2, v0, v1
    :try_end_0
    .catch Ljava/lang/NoSuchFieldError; {:try_start_0 .. :try_end_0} :catch_0

    goto :next_0
    :catch_0
    move-exception v0
    :next_0

    :try_start_1
    sget-object v0, Lx/User$2;->$SwitchMap$x$E:[I
    sget-object v1, Lx/E;->C:Lx/E;
    invoke-virtual {v1}, Lx/E;->ordinal()I
    move-result v1
    const/4 v2, 0x2
    aput v2, v0, v1
    :try_end_1
    .catch Ljava/lang/NoSuchFieldError; {:try_start_1 .. :try_end_1} :catch_1

    goto :next_1
    :catch_1
    move-exception v0
    :next_1
    return-void
.end method
