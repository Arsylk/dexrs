.class public final synthetic Lfx/kotlin/collections/CollectionsKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/kotlin/collections/CollectionsKt$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    iget-byte p0, p0, Lfx/kotlin/collections/CollectionsKt$0;->$r8$classId:B

    packed-switch p0, :pswitch_data_0

    check-cast p1, Lfx/kotlin/collections/Person;

    invoke-static {p1}, Lfx/kotlin/collections/CollectionsKt;->$r8$lambda$OZBlMT0rLeOILUw29bgQoF4wvqw(Lfx/kotlin/collections/Person;)Ljava/lang/CharSequence;

    move-result-object p0

    return-object p0

    :pswitch_0
    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-static {p0}, Lfx/kotlin/collections/CollectionsKt;->$r8$lambda$UQsr_xT0m101shmfmec2Z60MeJE(I)Z

    move-result p0

    invoke-static {p0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object p0

    return-object p0

    :pswitch_1
    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-static {p0}, Lfx/kotlin/collections/CollectionsKt;->$r8$lambda$Q0Wv86nwegepnnL1-6JuRjaqVDI(I)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    :pswitch_2
    check-cast p1, Ljava/lang/Integer;

    invoke-virtual {p1}, Ljava/lang/Integer;->intValue()I

    move-result p0

    invoke-static {p0}, Lfx/kotlin/collections/CollectionsKt;->$r8$lambda$tHM_ClxGkkyP7aTkjOUDQBxtWRc(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
