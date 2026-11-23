.class public final synthetic Ll0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lu1;


# instance fields
.field public final synthetic a:B

.field public final synthetic b:I

.field public final synthetic c:Ljava/lang/Object;

.field public final synthetic d:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;Ljava/lang/Object;IB)V
    .registers 5

    .line 1
    iput-byte p4, p0, Ll0;->a:B

    .line 2
    .line 3
    iput-object p1, p0, Ll0;->c:Ljava/lang/Object;

    .line 4
    .line 5
    iput-object p2, p0, Ll0;->d:Ljava/lang/Object;

    .line 6
    .line 7
    iput p3, p0, Ll0;->b:I

    .line 8
    .line 9
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 10
    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget-byte v0, p0, Ll0;->a:B

    .line 2
    .line 3
    iget v1, p0, Ll0;->b:I

    .line 4
    .line 5
    iget-object v2, p0, Ll0;->d:Ljava/lang/Object;

    .line 6
    .line 7
    iget-object p0, p0, Ll0;->c:Ljava/lang/Object;

    .line 8
    .line 9
    packed-switch v0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    check-cast p0, Ljava/util/List;

    .line 13
    .line 14
    check-cast v2, Lv1;

    .line 15
    .line 16
    check-cast p1, Lu0;

    .line 17
    .line 18
    check-cast p2, Ljava/lang/Integer;

    .line 19
    .line 20
    or-int/lit8 v1, v1, 0x1

    .line 21
    .line 22
    invoke-static {v1}, Lk7;->j(I)I

    .line 23
    .line 24
    .line 25
    move-result p2

    .line 26
    invoke-static {p0, v2, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Each(Ljava/util/List;Lv1;Lu0;I)V

    .line 27
    .line 28
    .line 29
    sget-object p0, Ld1;->k:Ld1;

    .line 30
    .line 31
    return-object p0

    .line 32
    :pswitch_0
    check-cast p0, Lg7;

    .line 33
    .line 34
    check-cast v2, Ljava/util/List;

    .line 35
    .line 36
    check-cast p1, Lu0;

    .line 37
    .line 38
    check-cast p2, Ljava/lang/Integer;

    .line 39
    .line 40
    or-int/lit8 v1, v1, 0x1

    .line 41
    .line 42
    invoke-static {v1}, Lk7;->j(I)I

    .line 43
    .line 44
    .line 45
    move-result p2

    .line 46
    invoke-static {p0, v2, p1, p2}, Lfx/kotlin/compose/ComposeKt;->App(Lg7;Ljava/util/List;Lu0;I)V

    .line 47
    .line 48
    .line 49
    sget-object p0, Ld1;->k:Ld1;

    .line 50
    .line 51
    return-object p0

    .line 52
    :pswitch_1
    check-cast p0, Ljava/lang/String;

    .line 53
    .line 54
    check-cast v2, Lu1;

    .line 55
    .line 56
    check-cast p1, Lu0;

    .line 57
    .line 58
    check-cast p2, Ljava/lang/Integer;

    .line 59
    .line 60
    or-int/lit8 v1, v1, 0x1

    .line 61
    .line 62
    invoke-static {v1}, Lk7;->j(I)I

    .line 63
    .line 64
    .line 65
    move-result p2

    .line 66
    invoke-static {p0, v2, p1, p2}, Lfx/kotlin/compose/ComposeKt;->Card(Ljava/lang/String;Lu1;Lu0;I)V

    .line 67
    .line 68
    .line 69
    sget-object p0, Ld1;->k:Ld1;

    .line 70
    .line 71
    return-object p0

    .line 72
    nop

    .line 73
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
