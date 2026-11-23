.class public final Lh;
.super Ljava/lang/Object;
.source "r8-map-id-b26b19b476e95be215f0c9f7b2777af314c81f144691c3a22101da79eef04d74"


# static fields
.field public static final synthetic b:Lh;

.field public static final c:Lh;


# instance fields
.field public final synthetic a:B


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Lh;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lh;-><init>(B)V

    .line 5
    .line 6
    .line 7
    sput-object v0, Lh;->b:Lh;

    .line 8
    .line 9
    new-instance v0, Lh;

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    invoke-direct {v0, v1}, Lh;-><init>(B)V

    .line 13
    .line 14
    .line 15
    sput-object v0, Lh;->c:Lh;

    .line 16
    .line 17
    return-void
.end method

.method public synthetic constructor <init>(B)V
    .registers 2

    .line 1
    iput-byte p1, p0, Lh;->a:B

    .line 2
    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final toString()Ljava/lang/String;
    .registers 2

    .line 1
    iget-byte v0, p0, Lh;->a:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    invoke-super {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    return-object p0

    .line 11
    :pswitch_0
    const-string p0, "kotlin.Unit"

    .line 12
    .line 13
    return-object p0

    .line 14
    nop

    .line 15
    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_0
    .end packed-switch
.end method
