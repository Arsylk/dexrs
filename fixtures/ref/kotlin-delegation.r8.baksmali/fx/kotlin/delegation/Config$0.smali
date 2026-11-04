.class public final synthetic Lfx/kotlin/delegation/Config$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function0;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/kotlin/delegation/Config$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke()Ljava/lang/Object;
    .registers 1

    iget-byte p0, p0, Lfx/kotlin/delegation/Config$0;->$r8$classId:B

    packed-switch p0, :pswitch_data_0

    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->$r8$lambda$63gEp75h-7OncB9Iswie155R0_g()Ljava/util/List;

    move-result-object p0

    return-object p0

    :pswitch_0
    invoke-static {}, Lfx/kotlin/delegation/DelegationKt;->$r8$lambda$KAm_NmIPg5eK-AKG437HI-nCQTg()I

    move-result p0

    :goto_0
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    :pswitch_1
    invoke-static {}, Lfx/kotlin/delegation/Config;->$r8$lambda$IqIRKdq-GhHpxIxhxBz1ddjuxjw()I

    move-result p0

    goto :goto_0

    :pswitch_2
    invoke-static {}, Lfx/kotlin/delegation/Config;->$r8$lambda$1lkoUJ0jwwvIQhXRVCA-UVMhUb4()Ljava/lang/String;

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
