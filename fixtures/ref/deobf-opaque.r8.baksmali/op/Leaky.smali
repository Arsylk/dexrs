.class public final Lop/Leaky;
.super Ljava/lang/Object;
.source "SourceFile"


# static fields
.field static final INSTANCE:Lop/Leaky;


# instance fields
.field final t:[I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 5
    new-instance v0, Lop/Leaky;

    invoke-direct {v0}, Lop/Leaky;-><init>()V

    sput-object v0, Lop/Leaky;->INSTANCE:Lop/Leaky;

    return-void
.end method

.method public constructor <init>()V
    .registers 5

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    const/4 v0, 0x7

    const/16 v1, 0x8

    const/4 v2, 0x5

    const/4 v3, 0x6

    .line 7
    filled-new-array {v2, v3, v0, v1}, [I

    move-result-object v0

    iput-object v0, p0, Lop/Leaky;->t:[I

    return-void
.end method

.method public static f(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 14
    sget-object v0, Lop/Leaky;->INSTANCE:Lop/Leaky;

    iget-object v0, v0, Lop/Leaky;->t:[I

    and-int/lit8 p0, p0, 0x3

    aget p0, v0, p0

    return p0
.end method


# virtual methods
.method public poke()V
    .registers 3

    .line 10
    iget-object v0, p0, Lop/Leaky;->t:[I

    const/4 v1, 0x0

    aput v1, v0, v1

    return-void
.end method
