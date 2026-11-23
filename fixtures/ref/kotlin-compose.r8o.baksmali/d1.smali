.class public final Ld1;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final synthetic b:Ld1;

.field public static final c:Ld1;

.field public static final synthetic d:Ld1;

.field public static final synthetic e:Ld1;

.field public static final f:Ld1;

.field public static final g:Ld1;

.field public static final h:Ld1;

.field public static final i:Ld1;

.field public static final j:Ld1;

.field public static final k:Ld1;


# instance fields
.field public final synthetic a:B


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Ld1;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 5
    .line 6
    .line 7
    sput-object v0, Ld1;->b:Ld1;

    .line 8
    .line 9
    new-instance v0, Ld1;

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 13
    .line 14
    .line 15
    sput-object v0, Ld1;->c:Ld1;

    .line 16
    .line 17
    new-instance v0, Ld1;

    .line 18
    .line 19
    const/4 v1, 0x2

    .line 20
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 21
    .line 22
    .line 23
    sput-object v0, Ld1;->d:Ld1;

    .line 24
    .line 25
    new-instance v0, Ld1;

    .line 26
    .line 27
    const/4 v1, 0x3

    .line 28
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 29
    .line 30
    .line 31
    sput-object v0, Ld1;->e:Ld1;

    .line 32
    .line 33
    new-instance v0, Ld1;

    .line 34
    .line 35
    const/4 v1, 0x4

    .line 36
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 37
    .line 38
    .line 39
    sput-object v0, Ld1;->f:Ld1;

    .line 40
    .line 41
    new-instance v0, Ld1;

    .line 42
    .line 43
    const/4 v1, 0x5

    .line 44
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 45
    .line 46
    .line 47
    sput-object v0, Ld1;->g:Ld1;

    .line 48
    .line 49
    new-instance v0, Ld1;

    .line 50
    .line 51
    const/4 v1, 0x6

    .line 52
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 53
    .line 54
    .line 55
    sput-object v0, Ld1;->h:Ld1;

    .line 56
    .line 57
    new-instance v0, Ld1;

    .line 58
    .line 59
    const/4 v1, 0x7

    .line 60
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 61
    .line 62
    .line 63
    sput-object v0, Ld1;->i:Ld1;

    .line 64
    .line 65
    new-instance v0, Ld1;

    .line 66
    .line 67
    const/16 v1, 0x8

    .line 68
    .line 69
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 70
    .line 71
    .line 72
    sput-object v0, Ld1;->j:Ld1;

    .line 73
    .line 74
    new-instance v0, Ld1;

    .line 75
    .line 76
    const/16 v1, 0x9

    .line 77
    .line 78
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 79
    .line 80
    .line 81
    sput-object v0, Ld1;->k:Ld1;

    .line 82
    .line 83
    return-void
.end method

.method public synthetic constructor <init>(B)V
    .registers 2

    .line 9
    iput-byte p1, p0, Ld1;->a:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public constructor <init>(Lf2;)V
    .registers 2

    .line 1
    const/16 p1, 0xd

    .line 2
    .line 3
    iput-byte p1, p0, Ld1;->a:B

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final toString()Ljava/lang/String;
    .registers 2

    .line 1
    iget-byte v0, p0, Ld1;->a:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    :pswitch_0
    invoke-super {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    return-object p0

    .line 11
    :pswitch_1
    const-string p0, "Empty"

    .line 12
    .line 13
    return-object p0

    .line 14
    :pswitch_2
    const-string p0, "kotlin.Unit"

    .line 15
    .line 16
    return-object p0

    .line 17
    :pswitch_3
    const-string p0, "StructuralEqualityPolicy"

    .line 18
    .line 19
    return-object p0

    .line 20
    :pswitch_4
    const-string p0, "ReferentialEqualityPolicy"

    .line 21
    .line 22
    return-object p0

    .line 23
    :pswitch_5
    const-string p0, "NeverEqualPolicy"

    .line 24
    .line 25
    return-object p0

    .line 26
    nop

    .line 27
    :pswitch_data_0
    .packed-switch 0x4
        :pswitch_5
        :pswitch_4
        :pswitch_0
        :pswitch_3
        :pswitch_0
        :pswitch_2
        :pswitch_1
    .end packed-switch
.end method
