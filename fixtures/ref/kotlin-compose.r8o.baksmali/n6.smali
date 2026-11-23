.class public final Ln6;
.super Le3;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ls1;


# static fields
.field public static final c:Ln6;

.field public static final d:Ln6;


# instance fields
.field public final synthetic b:B


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Ln6;

    .line 2
    .line 3
    const/4 v1, 0x1

    .line 4
    const/4 v2, 0x0

    .line 5
    invoke-direct {v0, v1, v2}, Ln6;-><init>(IB)V

    .line 6
    .line 7
    .line 8
    sput-object v0, Ln6;->c:Ln6;

    .line 9
    .line 10
    new-instance v0, Ln6;

    .line 11
    .line 12
    const/4 v2, 0x1

    .line 13
    invoke-direct {v0, v1, v2}, Ln6;-><init>(IB)V

    .line 14
    .line 15
    .line 16
    sput-object v0, Ln6;->d:Ln6;

    .line 17
    .line 18
    return-void
.end method

.method public synthetic constructor <init>(IB)V
    .registers 3

    .line 1
    iput-byte p2, p0, Ln6;->b:B

    .line 2
    .line 3
    invoke-direct {p0, p1}, Le3;-><init>(I)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 1
    iget-byte p0, p0, Ln6;->b:B

    .line 2
    .line 3
    packed-switch p0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    check-cast p1, Lm6;

    .line 7
    .line 8
    sget-object p0, Ld1;->k:Ld1;

    .line 9
    .line 10
    return-object p0

    .line 11
    :pswitch_0
    check-cast p1, Lm6;

    .line 12
    .line 13
    sget-object p0, Ld1;->k:Ld1;

    .line 14
    .line 15
    return-object p0

    .line 16
    nop

    .line 17
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
