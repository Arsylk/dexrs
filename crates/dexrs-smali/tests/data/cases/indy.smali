.class public Lfx/Indy;
.super Ljava/lang/Object;


# direct methods
.method static go(I)V
    .registers 2

    invoke-custom {p0}, call_site_0("run", (I)V, 0x2a)@Lfx/Indy;->bsm(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;I)Ljava/lang/invoke/CallSite;

    invoke-custom/range {p0 .. p0}, call_site_0("run", (I)V, 0x2a)@Lfx/Indy;->bsm(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;I)Ljava/lang/invoke/CallSite;

    invoke-polymorphic {v0, p0}, Ljava/lang/invoke/MethodHandle;->invoke([Ljava/lang/Object;)Ljava/lang/Object;, (Ljava/lang/String;)I

    const-method-handle v0, instance-get@Lfx/Indy;->f:I

    const-method-type v0, (Ljava/lang/String;)I

    return-void
.end method
